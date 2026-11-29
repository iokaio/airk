# Independent grading for covering-test ranks

`hook_rank_study.py freeze` seals three separate private files from a predeclared private design. The scorer receives task text and candidate passages. The actor receives the task and common starting read. Only the judge receives expected method and file identities, source assertions, answer criteria and the predeclared primary task. Keep the judge directory outside the actor workspace and the score request. The maintained driver contains no study answers.

From the checked same-human Windows shell, create and audit the three private parent directories first. Run Python with bytecode writes disabled.

```powershell
python -B scripts/arbiter-answer-eval/hook_rank_study.py freeze --plan $privateDesign --score $scoreFile --actor $actorFile --gold $goldFile
python -B scripts/arbiter-answer-eval/hook_rank_study.py grade --score $scoreFile --gold $goldFile --results $normalizedReceipts --output $grade
```

Each frozen row pins the proposed candidate file hash and passage hash. The expected corpus is verified against live native candidates before drawing conclusions about product routing. If the retriever changes the candidate set, retain every returned row, record missing and additional candidates, and distinguish retrieval misses from ordering misses.

The normalized score receipt includes the SHA-256 of the sealed score file and rows keyed by case and arm. Each row carries the complete candidate ID to score map, actual candidate list when distinct from the proposed list, native verification indicator, raw receipt SHA-256, actual bounded clue set, scoring string, optional delivered candidate, delivered bytes, scoring duration and hook wait in milliseconds. Preserve model identity, selection order and raw native evidence in the source receipt. The no-model arm follows its observed ordering. Handle equal scores as ties. A target that occupies one of two tied top positions earns half-credit for method relevance even when the actual delivered item differs. The grade reports delivered-file and delivered-method correctness separately.

Report the four primary prompt pairs across their designated modes, all missing cases and inputs that collapse to the same bounded clues. Full-prompt and opposite/neutral query scoring are offline controls. Only a live hook receipt measures waiting time or injected context. Only a matched actor stream measures subsequent navigation, tool use, final correctness and billed cost. Inspect final answers and the frozen grade criteria without their treatment labels. Use the ordinary coding verifier for approved coding tasks. Synthetic fixtures have no field-effectiveness interpretation.

The authenticated local scorer owner runs the full and neutral prompt control through the existing 4B instance. It verifies the service identity before and after scoring. The independent offline grade reuses the opposite prompt's observed scores only for cases with identical candidate IDs, passages and ordering.

```powershell
python -B scripts/arbiter-answer-eval/heron_score_intents.py --inputs $scoreFile --inputs-sha256 $frozenSha --state $modelState --output $raw4b
python -B scripts/arbiter-answer-eval/hook_rank_study.py offline --score $scoreFile --gold $goldFile --results $raw4b --output $offlineGrade
python -B scripts/arbiter-answer-eval/hook_rank_study.py actor --case $caseId --score $scoreFile --gold $goldFile --session $closedActorFolder --output $privateActions --packet $blindPacket
```

The actor observer joins the exact source Read to its completed result before counting subsequent tool choices. Calls already issued in the same assistant message remain prior decisions. Missing anchor or subsequent Read remains unknown. Blind packets contain the original question, answer, independent criteria and source proof. Session metrics and treatment identifiers stay outside the packet.
