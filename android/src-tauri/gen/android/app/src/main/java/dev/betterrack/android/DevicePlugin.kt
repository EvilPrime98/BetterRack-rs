package dev.betterrack.android

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.DocumentsContract
import androidx.activity.result.ActivityResult
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.net.HttpURLConnection
import java.net.URL
import kotlin.concurrent.thread

@InvokeArg
class KeepAliveArgs {
  var text: String? = null
}

@InvokeArg
class UrlArgs {
  lateinit var url: String
}

@InvokeArg
class SaveFileArgs {
  lateinit var url: String
  lateinit var name: String
}

@InvokeArg
class KeyArgs {
  var key: String = ""
}

private fun isWeb(url: String) = Uri.parse(url).scheme?.lowercase() in listOf("http", "https")

@TauriPlugin
class DevicePlugin(private val activity: Activity) : Plugin(activity) {
  private var askedForNotifications = false

  @Command
  fun keepAlive(invoke: Invoke) {
    val text = invoke.parseArgs(KeepAliveArgs::class.java).text
    val service = Intent(activity, KeepAliveService::class.java)
    try {
      if (text == null) {
        activity.stopService(service)
      } else {
        askForNotifications()
        activity.startForegroundService(service.putExtra(KeepAliveService.TEXT, text))
      }
      invoke.resolve()
    } catch (e: RuntimeException) {
      invoke.reject(e.message)
    }
  }

  private fun askForNotifications() {
    if (Build.VERSION.SDK_INT < 33 || askedForNotifications) return
    askedForNotifications = true
    val permission = Manifest.permission.POST_NOTIFICATIONS
    if (activity.checkSelfPermission(permission) != PackageManager.PERMISSION_GRANTED) {
      activity.runOnUiThread { activity.requestPermissions(arrayOf(permission), 1) }
    }
  }

  @Command
  fun openUrl(invoke: Invoke) {
    val url = invoke.parseArgs(UrlArgs::class.java).url
    if (!isWeb(url)) return invoke.reject("Only web links can be opened.")
    try {
      activity.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
      invoke.resolve()
    } catch (e: RuntimeException) {
      invoke.reject("No app can open this link.")
    }
  }

  @Command
  fun saveFile(invoke: Invoke) {
    val args = invoke.parseArgs(SaveFileArgs::class.java)
    if (!isWeb(args.url)) return invoke.reject("Only web links can be saved.")
    val intent = Intent(Intent.ACTION_CREATE_DOCUMENT)
      .addCategory(Intent.CATEGORY_OPENABLE)
      .setType("application/octet-stream")
      .putExtra(Intent.EXTRA_TITLE, args.name)
    startActivityForResult(invoke, intent, "fileChosen")
  }

  @ActivityCallback
  fun fileChosen(invoke: Invoke, result: ActivityResult) {
    val target = result.data?.data
    if (result.resultCode != Activity.RESULT_OK || target == null) {
      return invoke.resolve(JSObject().put("saved", false))
    }
    val url = invoke.parseArgs(SaveFileArgs::class.java).url
    val resolver = activity.applicationContext.contentResolver
    thread {
      try {
        val connection = URL(url).openConnection() as HttpURLConnection
        try {
          check(connection.responseCode == 200) { "The server answered ${connection.responseCode}." }
          connection.inputStream.use { input ->
            checkNotNull(resolver.openOutputStream(target)).use { input.copyTo(it) }
          }
        } finally {
          connection.disconnect()
        }
        invoke.resolve(JSObject().put("saved", true))
      } catch (e: Exception) {
        runCatching { DocumentsContract.deleteDocument(resolver, target) }
        invoke.reject(e.message ?: "The file could not be saved.")
      }
    }
  }

  @Command
  fun loadKey(invoke: Invoke) {
    invoke.resolve(JSObject().put("key", KeyVault.load(activity)))
  }

  @Command
  fun saveKey(invoke: Invoke) {
    try {
      KeyVault.save(activity, invoke.parseArgs(KeyArgs::class.java).key)
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject("The key could not be stored: ${e.message}")
    }
  }
}
