# Skill Library writes for one profile

Keep and Remove now share a process-wide write lock keyed by the canonical library path. Keep the window busy guard: Electron also disables Keep while another action is pending, and the native guard prevents a synchronous Remove from blocking the window behind a download. Electron leaves Remove available and queues it asynchronously.

## Instance inventory

| Site | Instance and use |
|---|---|
| `apps/native/core/src/skill_library.rs:350–361` | `new` looks up the shared mutex and `for_store` calls it with the profile’s `skill-library` directory. |
| `apps/native/src/ui/skills_from_github.rs:84–90,110–137` | A new instance goes into the worker for each Look or Keep. Look reads. Keep can change the index and installed skills. |
| `apps/native/src/ui/skills_from_github.rs:95–99` | Reload makes an offline instance to list the kept sources. It only reads. |
| `apps/native/src/ui/skills_from_github.rs:173–182` | Remove makes another offline instance and writes against the same profile. |
| Native tests | `core/src/skill_library_tests.rs:123–125,524` creates instances for temporary roots, including reopen cases through the test helper. `src/ui/skills_from_github_tests.rs:128,191` and `src/ui/skill_remove_tests.rs:77` make offline readers to check disk results. |
| Electron | `apps/desktop/src/main/index.ts:787` makes one production instance. IPC at :9267–9296 uses that instance for preview, install, list, and remove. The temporary instances are in `skills-kept-from-github.test.ts` and `popular-skill-packs-fit-and-agent-copies-are-chosen.test.ts`. |

## What could be lost

Before the shared lock, both native mutators took their instance lock, read the same `library.json`, changed directories under `skills/`, then replaced the index. See `skill_library.rs:518–600,603–614`. If Remove runs while Keep is staging downloads, the Keep may later publish an older index that lists the removed pack again without its files. If Remove publishes last from its older snapshot, it can erase the new Keep from the index and leave its files unlisted. For the same repository, either operation can also delete a directory the other just installed. Independent Keep/Keep or Remove/Remove callers can lose updates in the same index. The current UI busy guard serializes its own write path. These are failure modes if a second writer is allowed through, not observed data loss.

Electron uses one promise queue per instance in `apps/desktop/src/main/skill-library.ts:233–236`. Install and remove both run on it at :388–389 and :468–469. Rejection settles the previous queue slot so the next operation can proceed. Preview and list do not write.

## Implemented boundary

The constructor resolves existing ancestors and appends any missing path components. An instance made before the library directory exists therefore shares its lock with one made after creation. The registry holds weak references, and both mutators keep the guard over the original transaction, including staging and index publication. The tests hold a download mid-Keep, check that a separate instance encounters the held lock, then compare its index with the installed directories for Keep/Remove and Keep/Keep. The lock covers one process.
