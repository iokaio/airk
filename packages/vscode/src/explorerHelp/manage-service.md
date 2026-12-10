---
id: management.service
title: Service and runtime
route: manage/service
area: management
aliases: start, stop, restart, upgrade, rollback, embedding, resources, local scoring, gte, MiniLM
related_airk_help: service-what, upgrade-airk, service-check, model-what, model-stages
---
# Service and runtime

Stopping the AIRK Service and reviewing its runtime are in Management → Service. **Stop for restart** records a restart request and stops the service; the management page does not start a replacement. After it stops, run `airk service start` locally or use AIRK: Start AIRK Service in VS Code. Then run `airk open` for a new browser session or reopen management in the editor after verifying the service connection.

Opening **Service** reads current resources automatically. **Refresh resources** reads them again. Resource summaries distinguish observed CPU and memory from configured reservations; unavailable measurements remain unavailable. Complete native results, including diagnostic fields, stay in **Details**.

Start at sign-in and restart/stop are separate task sections.

## Local scoring

Open Management → Local scoring to inspect gte-reranker-modernbert-base, its revision, file verification and CPU scoring readiness. The built-in INT8 model works offline. Indexing and scoring run on the CPU on every platform. Scoring uses the built-in INT8 model. Search reranking and Screen context selection both default on. Turn either setting off independently here.
