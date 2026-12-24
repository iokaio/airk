# Find where a feature starts

Take the user from a question to the code that answers it, along one path they can follow.

## You need

- The feature, behavior or name to find.
- The project or folder it belongs to. AIRK's selection can be wider than the task.

## Steps

**Limit: 10 reads.**

1. **Start from what you have.** Open an indexed path or issued reference with `read_source`. For a search expression the user gave you, run it with `search`. For a bare name, start with an exact `search`. Otherwise call `project_overview` with `brief=true` and pick the component that its cited start points support.
2. **Learn the local words.** Use `search` for the user's term, then for the words the project uses instead. Three alternatives are enough. If a word means different things in two projects, name the project with each meaning.
3. **Open the code that does the work** with `read_source`. A proposal, example, test or copy is an alternative to discard. A document about the code shows only what the document says.
4. **Look for what reaches it.** Use `related_code` for calls, registrations and routes, and follow them to the entry. If the selection shows none, the entry is unverified. The working code is then the best supported place to start.
5. **Find the rule that governs it.** Search for a decision or specification. Note whether it is proposed, accepted or replaced.

## Stop when

- one path from a confirmed entry to the working code is cited, or
- the working code is cited and nothing in the selection shows what reaches it, or
- two candidates remain and no source separates them, or
- you reach the limit.

## Answer with

1. **Start here:** the location, and whether it is a confirmed entry or the best supported start.
2. **Path:** each step with its citation and how you know. Name the first step that nothing proves.
3. **Local words:** term, meaning, project. Only the ones the user needs.
4. **Rules:** the decision or specification and its status.
5. **Open:** discarded candidates with the reason, and what you did not or could not read.
