# Skill Library writes for one profile

Keep the native Remove busy guard until Keep and Remove share one write lock for the profile. Each call to `SkillLibrary::for_store` builds a fresh instance. Its `changing: Mutex<()>` protects only that instance, even when another instance uses the same profile folder.

## Instance inventory

| Site | Instance and use |
|---|---|
| `apps/native/core/src/skill_library.rs:350–361` | `new` allocates the mutex and `for_store` calls it with the profile’s `skill-library` directory. |
| `apps/native/src/ui/skills_from_github.rs:84–90,110–137` | A new instance goes into the worker for each Look or Keep. Look reads. Keep can change the index and installed skills. |
| `apps/native/src/ui/skills_from_github.rs:95–99` | Reload makes an offline instance to list the kept sources. It only reads. |
| `apps/native/src/ui/skills_from_github.rs:173–182` | Remove makes another offline instance and writes against the same profile. |
| Native tests | `core/src/skill_library_tests.rs:123–125,524` creates instances for temporary roots, including reopen cases through the test helper. `src/ui/skills_from_github_tests.rs:128,191` and `src/ui/skill_remove_tests.rs:77` make offline readers to check disk results. |
| Electron | `apps/desktop/src/main/index.ts:787` makes one production instance. IPC at :9267–9296 uses that instance for preview, install, list, and remove. The temporary instances are in `skills-kept-from-github.test.ts` and `popular-skill-packs-fit-and-agent-copies-are-chosen.test.ts`. |

## What could be lost

Both native mutators take their instance lock, read the same `library.json`, change directories under `skills/`, then replace the index. See `skill_library.rs:518–600,603–614`. If Remove runs while Keep is staging downloads, the Keep may later publish an older index that lists the removed pack again without its files. If Remove publishes last from its older snapshot, it can erase the new Keep from the index and leave its files unlisted. For the same repository, either operation can also delete a directory the other just installed. Independent Keep/Keep or Remove/Remove callers can lose updates in the same index. The current UI busy guard serializes its own write path. These are failure modes if a second writer is allowed through, not observed data loss.

Electron uses one promise queue per instance in `apps/desktop/src/main/skill-library.ts:233–236`. Install and remove both run on it at :388–389 and :468–469. Rejection settles the previous queue slot so the next operation can proceed. Preview and list do not write.

## Smallest fix

Share the existing lock by canonical profile-library root across all native instances in the process. Keep its current scope from record read through directory changes and index publication. A weak registry of shared mutexes in the core constructor would let production and tests keep their separate clients while sharing the write boundary. If multiple processes can use the same native profile simultaneously, use a profile file lock at that same transaction boundary too. Before changing the UI guard, test two instances against the same temporary profile with a controlled pause mid-Keep. Confirm that Remove waits, both results reflect the order, and the final index and installed directories agree.
