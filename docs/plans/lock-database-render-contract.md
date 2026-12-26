# Plan — Lock database schema/dialect after a render

**Status:** proposed; not started.

## Goal

Stop a database definition's `schema` or `dialect` from changing once any view bound to it
has a rendered layout (`view_layouts` row). Existing layouts were generated and validated
against that schema and dialect, so letting them change silently points rendered artifacts
at a database they were not rendered against.

Changing the connection URL remains allowed, because credentials and hosts rotate. A URL
change can still break stored queries if it points at different data or a different schema
shape, so that stays a documented warning rather than a server-side lock.

## Current behavior

- `PATCH /databases/{database_id}` passes `schema` and `dialect` through
  `DatabasesService::update` into `DatabasesRepository::update`, with no dependent-view check.
- `POST /databases` by existing name is an upsert in `DatabasesService::register`; it also
  updates `schema` and `dialect`, so a guard only on PATCH is bypassable.
- Views reference `views.database_id`; a rendered view has live rows in `view_layouts`.
  Live rows are exposed through `vw_views` / `vw_view_layouts`.

## Design

- Add a new databases error, e.g. `DatabasesError::HasRenderedViews` (final name TBD):
  stable message such as "database schema or dialect cannot change after a view has been
  rendered". Include the database id as response context, matching `HasViews`.
- Return **`409 Conflict`** from the route. This is a state conflict with existing rendered
  views, not a malformed request, so it matches the existing `HasViews` / `NameConflict`
  mapping rather than `422`.
- Enforce in the repository layer, inside the same scoped transaction as the update:
  - Check only when `schema` or `dialect` actually differs from the persisted row; a PATCH
    that repeats the current values must still succeed.
  - Query for `EXISTS` over `vw_views` joined to `vw_view_layouts` for the org and database
    id, with live rows (prefer the view relations so soft-deleted rows stay out).
  - Have the repository expose the check (or perform it inside `DatabasesRepository::update`)
    and propagate the error up through `DatabasesService::update`; ideally check before the
    service updates the encrypted URL secret so a rejected patch does no work. Transaction
    rollback still protects the secret if the check stays in the repository write.
  - Apply the same guard to `DatabasesService::register` when the existing name would change
    `schema` or `dialect`.
- Concurrency: a background render could insert a layout after the check. Decide whether to
  accept that narrow race for now or lock the database row on the render path / enforce the
  invariant with a database trigger; keep the first implementation simple unless this races
  in practice.
- Update the route's OpenAPI description and `409` response; update `Database` patch docs.

## URL warning

Document in product docs (currently
`apps/cherry-docs/src/content/docs/guides/connect-a-database.mdx` and
`concepts/databases.mdx`, renamed by the `cherry-web` plan):

- Changing the URL is allowed, including credential rotation.
- If the new target has different data, a different effective schema, or incompatible
  access, existing rendered layouts may fail on read; re-render affected views after a
  material change instead of treating URL changes as free.
- Schema and dialect are locked once a view has a rendered layout.

## Tests and acceptance

- Service/integration coverage: create database + view + layout; PATCH schema or dialect
  returns `HasRenderedViews`; PATCH URL or name succeeds; same-value schema/dialect PATCH
  succeeds; view without a layout still permits schema/dialect changes.
- `POST /databases` existing-name schema/dialect change follows the same guard.
- Server e2e/OpenAPI coverage for `409` and response context.
- Docs warning present.
