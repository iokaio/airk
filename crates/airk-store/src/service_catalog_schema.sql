-- SPDX-License-Identifier: Apache-2.0
-- The complete service registry, schema 15. It is created whole, accepted
-- alone and never migrated: an older registry is refused, and its indexes are
-- rebuilt. `catalog::create_schema` adds the generated capacity and write
-- triggers.

CREATE TABLE projects(binding TEXT PRIMARY KEY, payload BLOB NOT NULL CHECK(length(payload)<=20480),
                epoch INTEGER NOT NULL CHECK(epoch>=0), paused INTEGER NOT NULL CHECK(paused IN(0,1)), registered INTEGER NOT NULL DEFAULT 1 CHECK(registered IN(0,1)), cleanup_guard TEXT CHECK(cleanup_guard IS NULL OR length(cleanup_guard)=64)) WITHOUT ROWID;

CREATE TABLE service_background(
 project TEXT PRIMARY KEY REFERENCES projects(binding),
 revision INTEGER NOT NULL CHECK(revision>=0),
 source_pending INTEGER NOT NULL CHECK(source_pending IN(0,1))) WITHOUT ROWID;

CREATE TABLE service_background_audit(
 project TEXT PRIMARY KEY REFERENCES projects(binding) ON DELETE CASCADE,
 revision INTEGER NOT NULL CHECK(revision>=0),
 campaign INTEGER NOT NULL CHECK(campaign>=0),
 job TEXT UNIQUE REFERENCES service_jobs(id) ON DELETE SET NULL,
 parked INTEGER NOT NULL CHECK(parked IN(0,1)),
 manual INTEGER NOT NULL CHECK(manual IN(0,1)),
 intent BLOB CHECK(intent IS NULL OR length(intent)<=4096),
 coverage BLOB CHECK(coverage IS NULL OR length(coverage)<=4096),
 blocked BLOB CHECK(blocked IS NULL OR length(blocked)<=4096),
 next_ms INTEGER NOT NULL CHECK(next_ms>=0),
 CHECK(parked=0 OR job IS NOT NULL)) WITHOUT ROWID;

CREATE TABLE service_configuration(
    job TEXT PRIMARY KEY REFERENCES service_jobs(id) ON DELETE CASCADE,
    payload BLOB NOT NULL CHECK(length(payload)<=16640),
    result BLOB NOT NULL CHECK(length(result)=16392));

CREATE TABLE service_events(
    seq INTEGER PRIMARY KEY AUTOINCREMENT, observed_ms INTEGER NOT NULL CHECK(observed_ms>=0),
    project TEXT NOT NULL CHECK(length(project)=64), kind TEXT NOT NULL CHECK(length(kind)<=32),
    job TEXT CHECK(job IS NULL OR length(job)=64), job_kind TEXT CHECK(job_kind IS NULL OR length(job_kind)<=16),
    epoch INTEGER CHECK(epoch IS NULL OR epoch>=0), attempts INTEGER CHECK(attempts IS NULL OR attempts BETWEEN 0 AND 3),
    code TEXT CHECK(code IS NULL OR length(code)<=128));

CREATE TABLE service_inspections(
    project TEXT PRIMARY KEY REFERENCES projects(binding),payload BLOB NOT NULL CHECK(length(payload)<=9216)) WITHOUT ROWID;

CREATE TABLE service_job_cancellation(
        job TEXT PRIMARY KEY REFERENCES service_jobs(id) ON DELETE CASCADE) WITHOUT ROWID;

CREATE TABLE service_job_recovery(
 job TEXT PRIMARY KEY REFERENCES service_jobs(id) ON DELETE CASCADE,
 reason TEXT NOT NULL CHECK(length(reason)<=128),condition BLOB NOT NULL CHECK(length(condition)<=1024),
 waiting INTEGER NOT NULL CHECK(waiting IN(0,1)),next_ms INTEGER NOT NULL,started_ms INTEGER NOT NULL) WITHOUT ROWID;

CREATE TABLE service_job_source(
        job TEXT PRIMARY KEY REFERENCES service_jobs(id) ON DELETE CASCADE,
        revision INTEGER NOT NULL CHECK(revision>=0)) WITHOUT ROWID;

CREATE TABLE service_jobs(
        seq INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE,
        project TEXT NOT NULL REFERENCES projects(binding), kind TEXT NOT NULL,
        state TEXT NOT NULL, epoch INTEGER NOT NULL CHECK(epoch>=0),
        attempts INTEGER NOT NULL CHECK(attempts>=0 AND attempts<=3),
        outcome BLOB CHECK(outcome IS NULL OR length(outcome)<=2048));

CREATE TABLE service_lifecycle(
        seq INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE,
        request BLOB NOT NULL CHECK(length(request)<=2048),
        phase TEXT NOT NULL CHECK(phase IN('draining','starting','complete','abandoned')));

CREATE TABLE service_lifecycle_state(
        id INTEGER PRIMARY KEY CHECK(id=1), stopped INTEGER NOT NULL CHECK(stopped IN(0,1)),
        instance TEXT CHECK(instance IS NULL OR length(instance)=32),
        keep_running INTEGER NOT NULL DEFAULT 1 CHECK(keep_running IN(0,1)));
INSERT INTO service_lifecycle_state VALUES(1,0,NULL,1);

CREATE TABLE service_maintenance(
        project TEXT PRIMARY KEY REFERENCES projects(binding),
        observation BLOB NOT NULL CHECK(length(observation)<=4096),
        pending INTEGER,failed INTEGER NOT NULL CHECK(failed IN(0,1)),
        retries INTEGER NOT NULL CHECK(retries BETWEEN 0 AND 7),next_ms INTEGER NOT NULL) WITHOUT ROWID;

CREATE TABLE service_meta(id INTEGER PRIMARY KEY CHECK(id=1), incarnation TEXT NOT NULL,
                revision INTEGER NOT NULL CHECK(revision>=0), request_epoch INTEGER NOT NULL CHECK(request_epoch>=0));

CREATE TABLE service_plan_items(
    plan TEXT NOT NULL REFERENCES service_plans(id) ON DELETE CASCADE,
    project TEXT NOT NULL REFERENCES projects(binding),phase TEXT NOT NULL,payload BLOB NOT NULL CHECK(length(payload)<=16384),
    attempts INTEGER NOT NULL CHECK(attempts BETWEEN 0 AND 3),next_ms INTEGER NOT NULL CHECK(next_ms>=0),
    PRIMARY KEY(plan,project)) WITHOUT ROWID;

CREATE TABLE service_plan_jobs(
    plan TEXT NOT NULL,project TEXT NOT NULL,step TEXT NOT NULL CHECK(step IN('inspect','action')),
    job TEXT NOT NULL REFERENCES service_jobs(id) ON DELETE CASCADE,
    FOREIGN KEY(plan,project) REFERENCES service_plan_items(plan,project) ON DELETE CASCADE,
    PRIMARY KEY(plan,project,step)) WITHOUT ROWID;

CREATE TABLE service_plan_requests(
    namespace TEXT NOT NULL,epoch INTEGER NOT NULL,nonce TEXT NOT NULL,caller TEXT NOT NULL,
    plan TEXT NOT NULL REFERENCES service_plans(id) ON DELETE CASCADE,
    PRIMARY KEY(namespace,epoch,nonce,caller)) WITHOUT ROWID;

CREATE TABLE service_plans(
    seq INTEGER PRIMARY KEY AUTOINCREMENT,id TEXT UNIQUE NOT NULL CHECK(length(id)=64),
    request BLOB NOT NULL CHECK(length(request)<=20000),engine TEXT NOT NULL CHECK(length(engine)=64),phase TEXT NOT NULL,
    paused INTEGER NOT NULL CHECK(paused IN(0,1)),paused_at INTEGER NOT NULL CHECK(paused_at>=0),canceled INTEGER NOT NULL CHECK(canceled IN(0,1)),
    preview TEXT,fallback_approved INTEGER NOT NULL CHECK(fallback_approved IN(0,1)),outcome TEXT,
    inspection_until INTEGER NOT NULL CHECK(inspection_until>=0),created_ms INTEGER NOT NULL CHECK(created_ms>=0),updated_ms INTEGER NOT NULL CHECK(updated_ms>=0));

CREATE TABLE service_private_paths(
    path TEXT PRIMARY KEY CHECK(length(path)<=4096)) WITHOUT ROWID;

-- The five folders of the installation that runs this registry. Sources never
-- overlap them.
CREATE TABLE service_installed_locations(
    role TEXT PRIMARY KEY CHECK(role IN('program','data','state','cache','logs')),
    path TEXT NOT NULL CHECK(length(CAST(path AS BLOB)) BETWEEN 1 AND 4096)) WITHOUT ROWID;

CREATE TABLE service_progress(
    project TEXT PRIMARY KEY REFERENCES projects(binding),
    job TEXT NOT NULL REFERENCES service_jobs(id) ON DELETE CASCADE,
    observation BLOB NOT NULL CHECK(length(observation)<=4096)) WITHOUT ROWID;

CREATE TABLE service_recovery_budget(
 scope TEXT PRIMARY KEY,engine TEXT NOT NULL,failures INTEGER NOT NULL CHECK(failures BETWEEN 0 AND 3),
 next_ms INTEGER NOT NULL,started_ms INTEGER NOT NULL,suppressed INTEGER NOT NULL CHECK(suppressed IN(0,1))) WITHOUT ROWID;

CREATE TABLE service_removed_projects(binding TEXT PRIMARY KEY CHECK(length(binding)=64),root_identity TEXT NOT NULL CHECK(length(root_identity)=64),removed_ms INTEGER NOT NULL CHECK(removed_ms>=0)) WITHOUT ROWID;

CREATE TABLE service_requests(
        namespace TEXT NOT NULL, epoch INTEGER NOT NULL CHECK(epoch>=0), nonce TEXT NOT NULL,
        caller TEXT NOT NULL, job TEXT NOT NULL REFERENCES service_jobs(id) ON DELETE CASCADE,
        PRIMARY KEY(namespace,epoch,nonce,caller)) WITHOUT ROWID;

CREATE TABLE service_retry_requests(
        namespace TEXT NOT NULL,epoch INTEGER NOT NULL,nonce TEXT NOT NULL,caller TEXT NOT NULL,
        source_job TEXT NOT NULL CHECK(length(source_job)=64),
        PRIMARY KEY(namespace,epoch,nonce,caller),
        FOREIGN KEY(namespace,epoch,nonce,caller) REFERENCES service_requests(namespace,epoch,nonce,caller) ON DELETE CASCADE) WITHOUT ROWID;

CREATE TABLE service_source_outcomes(
        project TEXT PRIMARY KEY REFERENCES projects(binding) ON DELETE CASCADE,
        seq INTEGER NOT NULL CHECK(typeof(seq)='integer' AND seq>0),
        job TEXT NOT NULL CHECK(length(job)=64),
        state TEXT NOT NULL CHECK(state IN('succeeded','failed','canceled')),
        outcome BLOB NOT NULL CHECK(length(outcome)<=2048)) WITHOUT ROWID;

CREATE TABLE service_watch(
        project TEXT PRIMARY KEY REFERENCES projects(binding),
        enabled INTEGER NOT NULL CHECK(enabled IN(0,1)),
        requested INTEGER NOT NULL CHECK(requested>=0),
        indexed INTEGER NOT NULL CHECK(indexed>=0 AND indexed<=requested),
        configuration_epoch INTEGER NOT NULL CHECK(configuration_epoch>=0),
        roots BLOB NOT NULL CHECK(length(roots)<=98304),roots_observed INTEGER NOT NULL CHECK(roots_observed IN(0,1)),
        native_roots INTEGER NOT NULL CHECK(native_roots BETWEEN 0 AND 17),
        backend TEXT NOT NULL,failure TEXT,observed_ms INTEGER,last_reconciled_ms INTEGER,
        attempts INTEGER NOT NULL CHECK(attempts BETWEEN 0 AND 3),next_ms INTEGER NOT NULL,
        blocked_revision INTEGER) WITHOUT ROWID;

CREATE TABLE service_watch_events(
        project TEXT PRIMARY KEY REFERENCES projects(binding),worker TEXT NOT NULL,
        configuration_epoch INTEGER NOT NULL CHECK(configuration_epoch>=0),
        sequence INTEGER NOT NULL CHECK(sequence>0)) WITHOUT ROWID;

CREATE TABLE service_watch_traversal(
        project TEXT PRIMARY KEY REFERENCES projects(binding) ON DELETE CASCADE,
        configuration_epoch INTEGER NOT NULL CHECK(configuration_epoch>=0),
        observation BLOB NOT NULL CHECK(length(observation)<=8192),
        observed_ms INTEGER NOT NULL CHECK(observed_ms>=0)) WITHOUT ROWID;

CREATE INDEX service_events_project ON service_events(project,seq);

CREATE INDEX service_jobs_pending ON service_jobs(project,state,seq);

CREATE UNIQUE INDEX service_lifecycle_active ON service_lifecycle((1)) WHERE phase NOT IN('complete','abandoned');

CREATE INDEX service_plan_items_stage ON service_plan_items(plan,phase,project);

CREATE INDEX service_plan_jobs_job ON service_plan_jobs(job);

CREATE TRIGGER service_event_accept AFTER INSERT ON service_jobs BEGIN
    INSERT INTO service_events(observed_ms,project,kind,job,job_kind,epoch,attempts)
    VALUES(CAST(unixepoch('subsec')*1000 AS INTEGER),NEW.project,'job_pending',NEW.id,NEW.kind,NEW.epoch,NEW.attempts);
END;

CREATE TRIGGER service_event_cancel AFTER INSERT ON service_job_cancellation BEGIN
    INSERT INTO service_events(observed_ms,project,kind,job,job_kind,epoch,attempts)
    SELECT CAST(unixepoch('subsec')*1000 AS INTEGER),project,'cancellation_requested',id,kind,epoch,attempts
    FROM service_jobs WHERE id=NEW.job;
END;

CREATE TRIGGER service_event_pause AFTER UPDATE OF paused ON projects WHEN NEW.paused<>OLD.paused BEGIN
    INSERT INTO service_events(observed_ms,project,kind) VALUES(CAST(unixepoch('subsec')*1000 AS INTEGER),NEW.binding,CASE WHEN NEW.paused=1 THEN 'paused' ELSE 'resumed' END);
END;

CREATE TRIGGER service_event_registration AFTER INSERT ON projects BEGIN
    INSERT INTO service_events(observed_ms,project,kind) VALUES(CAST(unixepoch('subsec')*1000 AS INTEGER),NEW.binding,'registered');
END;

CREATE TRIGGER service_event_retry AFTER INSERT ON service_retry_requests BEGIN
    INSERT INTO service_events(observed_ms,project,kind,job,job_kind,epoch,attempts)
    SELECT CAST(unixepoch('subsec')*1000 AS INTEGER),j.project,'job_retry_requested',j.id,j.kind,j.epoch,j.attempts
    FROM service_jobs j JOIN service_requests r ON r.job=j.id WHERE r.namespace=NEW.namespace AND r.epoch=NEW.epoch AND r.nonce=NEW.nonce AND r.caller=NEW.caller;
END;

CREATE TRIGGER service_event_transition AFTER UPDATE ON service_jobs
WHEN NEW.state<>OLD.state OR NEW.epoch<>OLD.epoch OR NEW.attempts<>OLD.attempts BEGIN
    INSERT INTO service_events(observed_ms,project,kind,job,job_kind,epoch,attempts,code)
    VALUES(CAST(unixepoch('subsec')*1000 AS INTEGER),NEW.project,'job_'||NEW.state,NEW.id,NEW.kind,NEW.epoch,NEW.attempts,
    CASE WHEN NEW.state='failed' THEN json_extract(CAST(NEW.outcome AS TEXT),'$.code') ELSE NULL END);
END;

CREATE TRIGGER service_event_watch AFTER UPDATE OF enabled ON service_watch WHEN NEW.enabled<>OLD.enabled BEGIN
    INSERT INTO service_events(observed_ms,project,kind) VALUES(CAST(unixepoch('subsec')*1000 AS INTEGER),NEW.project,
    CASE WHEN NEW.enabled=1 THEN 'watch_enabled' ELSE 'watch_disabled' END);
END;

CREATE TRIGGER service_events_bound AFTER INSERT ON service_events BEGIN
    DELETE FROM service_events WHERE seq <= NEW.seq-1024;
END;

CREATE TRIGGER service_source_outcome_updated AFTER UPDATE OF state,outcome ON service_jobs
    WHEN NEW.state IN('succeeded','failed','canceled') AND EXISTS(SELECT 1 FROM service_job_source WHERE job=NEW.id)
    BEGIN
        INSERT INTO service_source_outcomes(project,seq,job,state,outcome) VALUES(NEW.project,NEW.seq,NEW.id,NEW.state,NEW.outcome)
        ON CONFLICT(project) DO UPDATE SET seq=excluded.seq,job=excluded.job,state=excluded.state,outcome=excluded.outcome
        WHERE excluded.seq>=service_source_outcomes.seq;
    END;

-- The catalog. `index_catalog_meta` has no row until admission.
CREATE TABLE index_catalog_meta(
 id INTEGER PRIMARY KEY CHECK(id=1),
 revision INTEGER NOT NULL CHECK(revision>=1),
 activated INTEGER NOT NULL CHECK(activated IN(0,1)),
 accepted_new_writes INTEGER NOT NULL CHECK(accepted_new_writes IN(0,1)),
 authority_contract INTEGER NOT NULL CHECK(authority_contract>=0),
 policy_contract INTEGER NOT NULL CHECK(policy_contract>=0),
 upgrade_id TEXT NOT NULL CHECK(length(upgrade_id)=32 AND upgrade_id NOT GLOB '*[^0-9a-f]*'),
 schema_digest TEXT NOT NULL CHECK(length(schema_digest)=64 AND schema_digest NOT GLOB '*[^0-9a-f]*'),
 origin_digest TEXT NOT NULL CHECK(length(origin_digest)=64 AND origin_digest NOT GLOB '*[^0-9a-f]*'));

CREATE TABLE index_definitions(
 id TEXT PRIMARY KEY CHECK(substr(id,1,4)='idx_' AND length(id)=36 AND substr(id,5) NOT GLOB '*[^0-9a-f]*'),
 legacy_binding TEXT NOT NULL UNIQUE CHECK(length(legacy_binding)=64 AND legacy_binding NOT GLOB '*[^0-9a-f]*'),
 active_registration TEXT REFERENCES projects(binding) ON DELETE SET NULL,
 backing_root TEXT NOT NULL CHECK(length(CAST(backing_root AS BLOB)) BETWEEN 1 AND 4096),
 data_root TEXT NOT NULL CHECK(length(CAST(data_root AS BLOB)) BETWEEN 1 AND 4096),
 namespace TEXT NOT NULL CHECK(namespace='collections-1.4'),
 collection TEXT NOT NULL CHECK(length(CAST(collection AS BLOB)) BETWEEN 1 AND 128),
 name TEXT NOT NULL CHECK(length(CAST(name AS BLOB)) BETWEEN 1 AND 256),
 definition_revision INTEGER NOT NULL CHECK(definition_revision>=1),
 source_revision INTEGER NOT NULL CHECK(source_revision>=1),
 policy_epoch INTEGER NOT NULL CHECK(policy_epoch>=0),
 policy_digest TEXT CHECK(policy_digest IS NULL OR length(policy_digest)=64 AND policy_digest NOT GLOB '*[^0-9a-f]*'),
 tombstone INTEGER NOT NULL CHECK(tombstone IN(0,1)),
 source_import_state TEXT NOT NULL CHECK(source_import_state IN('complete','pending_metadata')),
 CHECK(active_registration IS NULL OR active_registration=legacy_binding),
 CHECK((policy_epoch=0 AND policy_digest IS NULL) OR (policy_epoch>0 AND policy_digest IS NOT NULL)),
 UNIQUE(data_root,namespace,collection)) WITHOUT ROWID;
CREATE TRIGGER index_definition_identity BEFORE UPDATE OF id,backing_root,namespace,collection ON index_definitions
 BEGIN SELECT RAISE(ABORT,'index backing identity is immutable'); END;
-- A reviewed move gives an index another storage folder. The registration names
-- its storage, so both change together, and never at the same source revision.
CREATE TRIGGER index_definition_storage BEFORE UPDATE OF legacy_binding,data_root ON index_definitions
 WHEN NEW.legacy_binding=OLD.legacy_binding OR NEW.data_root=OLD.data_root OR NEW.source_revision<=OLD.source_revision
 BEGIN SELECT RAISE(ABORT,'index storage changes only with a move'); END;

CREATE TABLE index_sources(
 id TEXT PRIMARY KEY CHECK(substr(id,1,4)='src_' AND length(id)=36 AND substr(id,5) NOT GLOB '*[^0-9a-f]*'),
 index_id TEXT NOT NULL REFERENCES index_definitions(id) ON DELETE RESTRICT,
 canonical_path TEXT NOT NULL CHECK(length(CAST(canonical_path AS BLOB)) BETWEEN 1 AND 32768),
 owner INTEGER NOT NULL CHECK(owner IN(0,1)),
 enabled INTEGER NOT NULL CHECK(enabled IN(0,1)),
 UNIQUE(index_id,id), UNIQUE(index_id,canonical_path)) WITHOUT ROWID;
CREATE UNIQUE INDEX index_sources_primary ON index_sources(index_id) WHERE owner=1;
CREATE TRIGGER index_source_identity BEFORE UPDATE OF id,index_id,canonical_path,owner ON index_sources
 BEGIN SELECT RAISE(ABORT,'source identity is immutable'); END;
CREATE TABLE index_source_aliases(
 index_id TEXT NOT NULL,
 source_id TEXT NOT NULL,
 alias TEXT NOT NULL CHECK(length(CAST(alias AS BLOB)) BETWEEN 1 AND 128),
 PRIMARY KEY(index_id,alias),
 FOREIGN KEY(index_id,source_id) REFERENCES index_sources(index_id,id) ON DELETE CASCADE) WITHOUT ROWID;
CREATE INDEX index_alias_source ON index_source_aliases(source_id);

CREATE TABLE query_projects(
 id TEXT PRIMARY KEY CHECK(substr(id,1,4)='prj_' AND length(id)=36 AND substr(id,5) NOT GLOB '*[^0-9a-f]*'),
 name TEXT NOT NULL CHECK(length(CAST(name AS BLOB)) BETWEEN 1 AND 256),
 definition_revision INTEGER NOT NULL CHECK(definition_revision>=1),
 scope_revision INTEGER NOT NULL CHECK(scope_revision>=1),
 defaults_revision INTEGER NOT NULL CHECK(defaults_revision>=1)) WITHOUT ROWID;
-- Rules keep a folder and root that have left the library, so neither column
-- is a foreign key: the rule is then in review, and only an edit removes it.
CREATE TABLE group_rules(
 project_id TEXT NOT NULL REFERENCES query_projects(id) ON DELETE CASCADE,
 id TEXT NOT NULL CHECK(substr(id,1,5)='rule_' AND length(id)=37 AND substr(id,6) NOT GLOB '*[^0-9a-f]*'),
 index_id TEXT NOT NULL CHECK(substr(index_id,1,4)='idx_' AND length(index_id)=36 AND substr(index_id,5) NOT GLOB '*[^0-9a-f]*'),
 source_id TEXT NOT NULL CHECK(substr(source_id,1,4)='src_' AND length(source_id)=36 AND substr(source_id,5) NOT GLOB '*[^0-9a-f]*'),
 mode TEXT NOT NULL CHECK(mode IN('subtree','repository','exclude')),
 path TEXT NOT NULL CHECK(length(CAST(path AS BLOB))<=4096),
 witness TEXT NOT NULL CHECK(length(witness)=64 AND witness NOT GLOB '*[^0-9a-f]*'),
 review TEXT CHECK(review IS NULL OR review IN('location_missing','root_replaced','boundary_lost','boundary_uncertain','folder_removed')),
 PRIMARY KEY(project_id,id)) WITHOUT ROWID;
CREATE INDEX group_rule_folders ON group_rules(index_id,project_id);
CREATE TRIGGER group_rules_folder_capacity BEFORE INSERT ON group_rules
 WHEN NOT EXISTS(SELECT 1 FROM group_rules WHERE project_id=NEW.project_id AND index_id=NEW.index_id)
  AND (SELECT count(DISTINCT index_id) FROM group_rules WHERE project_id=NEW.project_id)>=32
 BEGIN SELECT RAISE(ABORT,'index catalog group capacity exceeded'); END;
CREATE TABLE project_default_indexes(
 project_id TEXT NOT NULL REFERENCES query_projects(id) ON DELETE CASCADE,
 index_id TEXT NOT NULL REFERENCES index_definitions(id) ON DELETE RESTRICT,
 PRIMARY KEY(project_id,index_id)) WITHOUT ROWID;

-- The one shared limit on what agents may read. No row means off.
CREATE TABLE agent_availability(
 index_id TEXT PRIMARY KEY REFERENCES index_definitions(id) ON DELETE RESTRICT,
 enabled INTEGER NOT NULL CHECK(enabled IN(0,1)),
 revision INTEGER NOT NULL CHECK(revision>=1),
 review TEXT CHECK(review IS NULL OR (enabled=1 AND review IN('root_replaced','roots_changed','exclusion_missing')))) WITHOUT ROWID;
CREATE TABLE agent_availability_roots(
 index_id TEXT NOT NULL REFERENCES agent_availability(index_id) ON DELETE CASCADE,
 source_id TEXT NOT NULL CHECK(substr(source_id,1,4)='src_' AND length(source_id)=36 AND substr(source_id,5) NOT GLOB '*[^0-9a-f]*'),
 witness TEXT NOT NULL CHECK(length(witness)=64 AND witness NOT GLOB '*[^0-9a-f]*'),
 PRIMARY KEY(index_id,source_id)) WITHOUT ROWID;
CREATE TABLE agent_availability_exclusions(
 index_id TEXT NOT NULL REFERENCES agent_availability(index_id) ON DELETE CASCADE,
 id TEXT NOT NULL CHECK(substr(id,1,5)='rule_' AND length(id)=37 AND substr(id,6) NOT GLOB '*[^0-9a-f]*'),
 source_id TEXT NOT NULL CHECK(substr(source_id,1,4)='src_' AND length(source_id)=36 AND substr(source_id,5) NOT GLOB '*[^0-9a-f]*'),
 path TEXT NOT NULL CHECK(length(CAST(path AS BLOB))<=4096),
 -- The excluded directory as the owner reviewed it. Null only for an
 -- exclusion kept while the folder is off that could not be found then.
 witness TEXT CHECK(witness IS NULL OR (length(witness)=64 AND witness NOT GLOB '*[^0-9a-f]*')),
 PRIMARY KEY(index_id,id)) WITHOUT ROWID;

-- A spelling of an excluded directory that the owner reviewed before the
-- system spelled it otherwise. It keeps denying for every registration until
-- each one that may publish it (`holder`) has republished without it. The first
-- publication observed afterwards sets `baseline`; a later one may release it.
CREATE TABLE agent_availability_retired(
 index_id TEXT NOT NULL REFERENCES agent_availability(index_id) ON DELETE CASCADE,
 source_id TEXT NOT NULL CHECK(substr(source_id,1,4)='src_' AND length(source_id)=36 AND substr(source_id,5) NOT GLOB '*[^0-9a-f]*'),
 path TEXT NOT NULL CHECK(length(path)>0 AND length(CAST(path AS BLOB))<=4096),
 holder TEXT NOT NULL CHECK(substr(holder,1,4)='idx_' AND length(holder)=36 AND substr(holder,5) NOT GLOB '*[^0-9a-f]*'),
 baseline TEXT CHECK(baseline IS NULL OR length(baseline)<=256),
 PRIMARY KEY(index_id,source_id,path,holder)) WITHOUT ROWID;

-- One revision for the whole service. It changes in the transaction of every
-- write that can change the effective limit, also for a folder that no reader
-- is told about.
CREATE TABLE agent_availability_fence(
 id INTEGER PRIMARY KEY CHECK(id=1),
 revision INTEGER NOT NULL CHECK(revision>=1));
INSERT INTO agent_availability_fence VALUES(1,1);
CREATE TRIGGER availability_fence_agent_availability_insert AFTER INSERT ON agent_availability
 BEGIN UPDATE agent_availability_fence SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER availability_fence_agent_availability_update AFTER UPDATE ON agent_availability
 BEGIN UPDATE agent_availability_fence SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER availability_fence_agent_availability_delete AFTER DELETE ON agent_availability
 BEGIN UPDATE agent_availability_fence SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER availability_fence_agent_availability_roots_insert AFTER INSERT ON agent_availability_roots
 BEGIN UPDATE agent_availability_fence SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER availability_fence_agent_availability_roots_update AFTER UPDATE ON agent_availability_roots
 BEGIN UPDATE agent_availability_fence SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER availability_fence_agent_availability_roots_delete AFTER DELETE ON agent_availability_roots
 BEGIN UPDATE agent_availability_fence SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER availability_fence_agent_availability_exclusions_insert AFTER INSERT ON agent_availability_exclusions
 BEGIN UPDATE agent_availability_fence SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER availability_fence_agent_availability_exclusions_update AFTER UPDATE ON agent_availability_exclusions
 BEGIN UPDATE agent_availability_fence SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER availability_fence_agent_availability_exclusions_delete AFTER DELETE ON agent_availability_exclusions
 BEGIN UPDATE agent_availability_fence SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER availability_fence_agent_availability_retired_insert AFTER INSERT ON agent_availability_retired
 BEGIN UPDATE agent_availability_fence SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER availability_fence_agent_availability_retired_delete AFTER DELETE ON agent_availability_retired
 BEGIN UPDATE agent_availability_fence SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER availability_fence_index_sources_insert AFTER INSERT ON index_sources
 BEGIN UPDATE agent_availability_fence SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER availability_fence_index_sources_update AFTER UPDATE OF enabled ON index_sources
 BEGIN UPDATE agent_availability_fence SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER availability_fence_index_sources_delete AFTER DELETE ON index_sources
 BEGIN UPDATE agent_availability_fence SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER availability_fence_index_definitions_update AFTER UPDATE OF active_registration,tombstone,source_import_state ON index_definitions
 WHEN NEW.active_registration IS NOT OLD.active_registration OR NEW.tombstone<>OLD.tombstone OR NEW.source_import_state<>OLD.source_import_state
 BEGIN UPDATE agent_availability_fence SET revision=revision+1 WHERE id=1; END;

CREATE TABLE index_contexts(
 id TEXT PRIMARY KEY CHECK(substr(id,1,4)='ctx_' AND length(id)=36 AND substr(id,5) NOT GLOB '*[^0-9a-f]*'),
 host TEXT NOT NULL CHECK(length(host)=64 AND host NOT GLOB '*[^0-9a-f]*'),
 context_key TEXT NOT NULL CHECK(length(context_key)=64 AND context_key NOT GLOB '*[^0-9a-f]*'),
 kind TEXT NOT NULL CHECK(kind IN('folder','workspace','empty','untitled','legacy_pending')),
 name TEXT NOT NULL CHECK(length(CAST(name AS BLOB)) BETWEEN 1 AND 256),
 revision INTEGER NOT NULL CHECK(revision>=1),
 UNIQUE(host,context_key)) WITHOUT ROWID;
CREATE TABLE context_projects(
 context_id TEXT NOT NULL REFERENCES index_contexts(id) ON DELETE CASCADE,
 project_id TEXT NOT NULL REFERENCES query_projects(id) ON DELETE CASCADE,
 PRIMARY KEY(context_id,project_id)) WITHOUT ROWID;
CREATE INDEX project_contexts ON context_projects(project_id,context_id);
CREATE TABLE context_default_indexes(
 context_id TEXT NOT NULL REFERENCES index_contexts(id) ON DELETE CASCADE,
 index_id TEXT NOT NULL REFERENCES index_definitions(id) ON DELETE RESTRICT,
 PRIMARY KEY(context_id,index_id)) WITHOUT ROWID;
CREATE INDEX index_context_defaults ON context_default_indexes(index_id,context_id);

CREATE TABLE index_operation_receipts(
 id TEXT PRIMARY KEY CHECK(length(id)=32 AND id NOT GLOB '*[^0-9a-f]*'),
 kind TEXT NOT NULL CHECK(length(CAST(kind AS BLOB)) BETWEEN 1 AND 32),
 stage TEXT NOT NULL CHECK(length(CAST(stage AS BLOB)) BETWEEN 1 AND 64),
 revision INTEGER NOT NULL CHECK(revision>=1),
 payload BLOB NOT NULL CHECK(length(payload)<=57344)) WITHOUT ROWID;

CREATE TABLE index_source_policies(
 index_id TEXT PRIMARY KEY REFERENCES index_definitions(id) ON DELETE RESTRICT,
 payload BLOB NOT NULL CHECK(length(payload)<=1048576),
 completion_reserve BLOB NOT NULL CHECK(length(completion_reserve)<=16384)) WITHOUT ROWID;

CREATE TABLE catalog_descriptions(
 kind TEXT NOT NULL CHECK(kind IN('index','project')),
 id TEXT NOT NULL CHECK(length(id)=36 AND substr(id,1,4)=CASE kind WHEN 'index' THEN 'idx_' ELSE 'prj_' END AND substr(id,5) NOT GLOB '*[^0-9a-f]*'),
 description TEXT NOT NULL CHECK(length(CAST(description AS BLOB)) BETWEEN 1 AND 1024),
 PRIMARY KEY(kind,id)) WITHOUT ROWID;
CREATE TRIGGER catalog_descriptions_capacity BEFORE INSERT ON catalog_descriptions
 WHEN (SELECT count(*) FROM catalog_descriptions)>=2048
 BEGIN SELECT RAISE(ABORT,'catalog description capacity exceeded'); END;
CREATE TRIGGER catalog_descriptions_project_delete AFTER DELETE ON query_projects
 BEGIN DELETE FROM catalog_descriptions WHERE kind='project' AND id=OLD.id; END;
