# Metron API: corrections and read shapes

`api.json` (OpenAPI 3.0) holds every endpoint, parameter and schema with these corrections applied.

Read this before `api.md`. Taken from the server source, commit `38f0f7f` (2026-12-03) of
https://github.com/Metron-Project/metron (GPL-3.0). `api.md` and `rate-limits.md` are that
repo's `api/README.md` and `api/RATELIMIT.md`, with only their cross-links renamed.

The read shapes below cover the catalog resources; for collection, pull list, wish list and
reading list use `api.json`. Nothing here was tested against the live API (it needs an account).

## Where `api.md` is wrong

| `api.md` says | The code does |
|---|---|
| Catalog list items have `slug` (and `founded`, `designation`) | arc, character, creator, team, universe, publisher, imprint lists return only `id`, `name`, `modified` |
| Issue detail has `page_count` | The field is `page` |
| Issue detail is "all list fields plus" | It has no `issue` display string |
| Series detail is "all list fields plus" | It has `name` and `sort_name`, not the `series` display string |
| `?status=continuing` / `completed` / ... | The filter takes integers: 1 Cancelled, 2 Completed, 3 Hiatus, 4 Ongoing. Responses return the label (`"Ongoing"`) |
| Collection filters `series_name`, `series_type`, `issue_number`, `publisher_*`, `imprint_*` | The API does not have them (they are website filters). Use `issue__series` for a series |
| Scrobble response has `read_dates`, `read_count`, `issue.series_name` | It has `id`, `issue`, `is_read`, `date_read`, `rating`, `created`, `modified` |
| The `issue` nested in collection and wish list items has `series_type` or no `year_began` | `issue.series` is `{id, name, volume, year_began}` |
| `POST pull_list/series/add`, `.../remove`, `wish_list/items/add`, `acquire` have no trailing slash | They need one |

Also missing from `api.md`: issue detail has `title` (collection title), `name` (array of story
titles), `alt_number`, and top-level `publisher` and `imprint`.

## Read shapes

`Ref` = `{id, name}`. `ListRef` = `{id, name, modified}`. `?` = may be null.
Optional text and image fields may come back empty.
Dates are `YYYY-MM-DD`; `modified` is ISO 8601. Lists are `{count, next, previous, results}`, 100 per page.

### `GET /api/issue/` (also every `issue_list/`)
`id`, `series {id, name, volume, year_began}`, `number` (string), `issue` (display string),
`cover_date`, `store_date?`, `image`, `cover_hash`, `modified`

No `cv_id` or `gcd_id` here, although both work as filters.

### `GET /api/issue/{id}/`
`id`, `publisher Ref`, `imprint Ref?`,
`series {id, name, alt_names[], sort_name, volume, year_began, series_type Ref, genres Ref[], language}`,
`number`, `alt_number`, `title`, `name[]`, `cover_date`, `store_date?`, `foc_date?`,
`price?` (decimal string), `price_currency` (`""` when no price), `rating Ref`, `sku`, `isbn`, `upc`,
`page?` (int), `desc`, `desc_is_solicitation`, `image`, `cover_hash`, `average_rating?`, `rating_count`,
`arcs ListRef[]`, `characters ListRef[]`, `teams ListRef[]`, `universes ListRef[]`,
`credits [{id, creator, role Ref[]}]` (`id` is the creator id, `creator` the creator name),
`reprints [{id, issue}]`, `variants [{name, price?, sku, upc, image}]`,
`cv_id?`, `gcd_id?`, `resource_url`, `modified`, `attribution [{source, url}]`

### `GET /api/series/` (also `publisher/{id}/series_list/`)
`id`, `series` (display string, e.g. `"Name (2018)"`, `"Name TPB (2018)"`), `year_began`, `year_end?`,
`volume`, `issue_count`, `publisher Ref`, `series_type Ref`, `cv_id?`, `gcd_id?`, `modified`

### `GET /api/series/{id}/`
`id`, `name`, `sort_name`, `alt_names[]`, `language`, `volume`, `series_type Ref`, `status`,
`publisher Ref`, `imprint Ref?`, `year_began`, `year_end?`, `desc`, `issue_count`, `genres Ref[]`,
`associated [{id, series}]`, `cv_id?`, `gcd_id?`, `resource_url`, `modified`, `attribution[]`

### Other details
All have `id`, `name`, `desc`, `image`, `resource_url`, `modified`, `attribution[]`, plus:

| Resource | Extra fields |
|---|---|
| arc | `cv_id?`, `gcd_id?` |
| character | `alias[]`, `creators ListRef[]`, `teams ListRef[]`, `universes ListRef[]`, `cv_id?`, `gcd_id?` |
| creator | `alias[]`, `birth?`, `death?`, `cv_id?`, `gcd_id?` |
| team | `creators ListRef[]`, `universes ListRef[]`, `cv_id?`, `gcd_id?` |
| universe | `publisher Ref`, `designation`, `gcd_id?` |
| publisher | `alt_names[]`, `founded?`, `country`, `cv_id?`, `gcd_id?` |
| imprint | `publisher Ref`, `founded?`, `cv_id?`, `gcd_id?` |

`GET /api/role/` and `GET /api/series_type/` are paginated lists of `Ref`.

## Notes for a client
- Every request needs auth. Prefer `Authorization: Bearer <token>`; the source says Basic auth is being phased out.
- Default limits are 20 requests/minute and 5,000/day, so matching a large library needs throttling and caching.
- Cheapest matching: `issue/?cv_id=` when the file already carries a Comic Vine id; otherwise
  `series/?q=` then `issue/?series_id=&number=`, then `issue/{id}/` for the full record.
