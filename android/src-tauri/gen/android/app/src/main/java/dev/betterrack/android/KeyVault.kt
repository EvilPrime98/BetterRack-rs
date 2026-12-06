package dev.betterrack.android

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

object KeyVault {
  private const val ALIAS = "betterrack-server-key"
  private const val ENTRY = "server_key"
  private const val IV_LENGTH = 12

  private fun prefs(context: Context) = context.getSharedPreferences("vault", Context.MODE_PRIVATE)

  private fun secret(): SecretKey {
    val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
    (store.getKey(ALIAS, null) as SecretKey?)?.let { return it }
    val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
    generator.init(
      KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
        .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
        .setKeySize(256)
        .build()
    )
    return generator.generateKey()
  }

  fun save(context: Context, key: String) {
    if (key.isEmpty()) {
      prefs(context).edit().remove(ENTRY).commit()
      return
    }
    val cipher = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, secret()) }
    val sealed = cipher.iv + cipher.doFinal(key.toByteArray())
    prefs(context).edit().putString(ENTRY, Base64.encodeToString(sealed, Base64.NO_WRAP)).commit()
  }

  fun load(context: Context): String {
    val stored = prefs(context).getString(ENTRY, null) ?: return ""
    return runCatching {
      val sealed = Base64.decode(stored, Base64.NO_WRAP)
      val cipher = Cipher.getInstance("AES/GCM/NoPadding")
      cipher.init(Cipher.DECRYPT_MODE, secret(), GCMParameterSpec(128, sealed, 0, IV_LENGTH))
      String(cipher.doFinal(sealed, IV_LENGTH, sealed.size - IV_LENGTH))
    }.getOrDefault("")
  }
}
