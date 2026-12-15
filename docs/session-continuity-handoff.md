# Handoff — 2026-11-08

## Richiesta e stato

Andrea ha chiesto di implementare le altre migliorie di
`docs/session-continuity-roadmap.md`, dopo `/handoff` e la documentazione
dell'autocompact già implementati. Ora chiede una nuova chat perché il contesto
sta terminando. Riprendere il lavoro esistente, senza ricominciare.

Repository: `/Users/andrea/dev/tmp/codex`. Tutte le modifiche sono nel working
tree, senza commit o push. Non annullarle. Il lavoro NON è ancora consegnato:
mancano il controllo finale degli schemi generati e la nuova build CLI.
Non dichiarare completata tutta la roadmap: i limiti della prima implementazione
sono espliciti in `session-continuity-implementation.md`.

Leggere prima questo file, `session-continuity-implementation.md` e la roadmap.
Non servono nuove autorizzazioni per completare test, correzioni e build.
Non avviare subagenti: le istruzioni attive li vietano senza richiesta esplicita.
Comunicare in italiano. Non utilizzare `sandbox_permissions` (approval never).

## Ultimo aggiornamento: generazione completata

**Prima di chiudere questa chat, il job sotto è terminato con exit 0:**
`recap 0`, `schemas 0`, `config-schema 0`. Quindi anche schemi normali,
artifact Python SDK e config schema sono stati generati. Non ci sono job noti
ancora attivi. Resta da ispezionare la diff finale generata e fare la build CLI.
Le note operative sotto descrivono il checkpoint precedente, non un job da
rilanciare automaticamente. Archive finale lean-ctx: `fd88d15fae711082`.

## Processo di validazione completato

Il job lean-ctx **`shell_5d7d1365c8c8e230`** ha eseguito:

```text
python3 /tmp/codex-continuity-validate.py recap schemas config-schema
```

Al checkpoint: `recap 0` (65 test passati); generazione schemi iniziata,
`codex-app-server-protocol` compilato e test writer in esecuzione.
Lo script poi genera gli artifact Python SDK tramite `uv`, quindi esegue
`codex-write-config-schema`.

**Il generatore cancella e ricrea le directory degli schemi.** Un `git status`
durante la scrittura mostrava circa 1.200 file, molti temporaneamente cancellati.
NON ripristinare quei file né interrompere il processo per quel motivo. Attendere
il risultato, poi esaminare la diff. Se interrotto, rieseguire il generatore.

Log completi: `/tmp/codex-continuity-validation/{recap,schemas,config-schema}.log`.
Lo script esiste su disco e accetta i nomi dei passi come argomenti per riprendere
solo quelli necessari. Altri nomi: `protocol`, `fingerprint`, `patch`, `lsp`,
`verification`. Ogni passo interrompe lo script su errore.

Per interrogare il job scoprire gli strumenti `mcp__lean_ctx__ctx_shell` tramite
`ALL_TOOLS`; usare `background_action: "status", job_id: ...`.
Se i job non sopravvivono alla nuova chat, controllare `ps` e i log prima di
lanciare compilazioni duplicate. Tutti gli altri job noti sono terminati.

## Strumenti e spazio disco

Preferire lean-ctx MCP per shell/letture/ricerche come richiesto dall'utente.
I comandi shell nativi vengono bloccati dagli hook. `apply_patch` funziona.
`ctx_read` rifiuta alcuni path fuori progetto: per i log nostri in `/tmp` usare
`ctx_shell` con `tail`/`rg`, `raw:true, inline:true` quando la compressione
nasconde gli errori utili.

Per TUTTE le build e gli script che lanciano Cargo impostare:

```text
CARGO_TARGET_DIR=/Users/andrea/.lean-ctx/build-cache/cargo-target
CARGO_INCREMENTAL=0
CARGO_PROFILE_DEV_DEBUG=0
CARGO_PROFILE_TEST_DEBUG=0
RUST_MIN_STACK=8388608
```

Le invocazioni Cargo annidate in Python non ereditavano automaticamente il
reindirizzamento lean-ctx: hanno creato una cache duplicata nel target del repo.
Quella cache è stata eliminata con `cargo clean --target-dir
/Users/andrea/dev/tmp/codex/codex-rs/target`, dopo aver verificato che nessun
processo la usasse. Recuperati 11 GiB, ultimo spazio libero circa 34 GiB.
La cache attiva e i binari restano nella directory lean-ctx sopra.

Non usare un lungo heredoc Python con `ctx_shell` per pipeline di build:
lean-ctx lo trasforma in `ctx_execute` e la chiamata scade dopo 120 secondi
lasciando il processo attivo senza un job gestibile. Scrivere uno script `/tmp`
e avviarlo con `run_in_background:true, timeout_ms:3600000`.

## Funzioni implementate

1. **Handoff strutturato persistente**:
   - Nuovo `protocol/src/continuity.rs`: record versionati, limiti di dimensione,
     stato del modello separato da evidenza runtime, rendering dal record.
   - `tui/src/app/recap.rs`: schema handoff richiede `state` (objective,
     constraints, decisions, completed_work, open_tasks, changed_files).
     Parser conserva compatibilità con recap senza state.
   - `app_server_session.rs`: allegato completo nella sorgente, link nella
     destinazione, copia fino a 5 verifiche recenti (16 KB), identità immutabile.
   - `app/event_dispatch.rs`, `app/session_lifecycle.rs`: salvano prima di
     trasferire; failure conserva sorgente e bozza, nessun turno inviato.
   - Fix necessario: `app-server/.../thread_attachments.rs` materializza un thread
     caricato non effimero prima di salvare il primo allegato. In
     `thread-store/src/local/thread_attachments.rs`, sotto lifecycle reservation,
     indicizza il SessionMeta JSONL già durevole se manca la riga SQLite legacy.
     Riusa `live_writer::index_attached_thread` reso `pub(super)`.
     Non indicizza thread ancora differiti/non persistiti. Test sulle cancellazioni
     concorrenti passati: non resuscita thread cancellati.
2. **Registro verifiche**: `core/src/session/verification.rs`, richiamato dagli
   eventi ExecCommandBegin/End persistiti. Esiti dal runtime, massimo 40 record.
   `git-utils/src/workspace_fingerprint.rs`: hash contenuti Git visibili, dirty,
   untracked, cancellati; budget 3 secondi/10.000 file/100 MiB. Unknown per remote,
   sottodirectory, letture ristrette, symlink/layout non supportati. Nessuna
   promessa su file ignorati, dipendenze o ambiente. `/checks` confronta solo il
   workspace corrente, per evitare scansioni lente di tutte le vecchie cwd.
   Ultima correzione protocollo: unwrap `-c/-lc` solo per shell note, evitando di
   classificare `echo -c 'cargo test'` come check. Test aggiunto, da rieseguire
   sul protocollo dopo questa ultima correzione.
3. **Ispettore contesto**: snapshot a TurnComplete in allegato `latest`, conteggi
   runtime separati dai byte JSON di istruzioni, storia, output e AdditionalTools.
   Definizioni non registrate = unavailable. `/context` mostra snapshot non live.
4. **LSP**: configurazione `language_servers` in config + config runtime; nuovo
   `core/src/language_server.rs` e handler tool in `tools/handlers/language_server.rs`.
   Usa executor, sandbox filesystem e rete esistenti; processo per richiesta,
   timeout 20 s, frame 4 MiB, documento 2 MiB, UTF-16, controllo versione/contenuto.
   Diagnostics/definition/references/rename preview. Nessun edit applicato dal
   server. Diagnostica dopo apply_patch opt-in, batch max 10 path/20 s. Tool e
   diagnostica automatica rispettano `root_capabilities_restricted`.
   Server persistenti e applicazione automatica rename volutamente esclusi.
5. **Timeline e compact selettivo**: `/timeline` mostra parent/fork/handoff e apre
   picker delle conversazioni correlate; usa resume esistente. `/compact N`
   aggiunge `keepRecentTurns` opzionale alla RPC e `Op::CompactWithRetention`.
   `core/src/compact.rs`: riassume solo il prefisso, conserva gli envelope del
   suffisso interi, rifiuta pending mail e contesto conservato troppo grande.
   Il drain mantiene isolato l'output finché il riepilogo è valido, anche per
   questa modalità. Compact normale/autocompact invariati. Nessun rollback file.
6. **Guardie patch**: `ApplyPatchAction.expected_contents`, confronto dopo
   approvazione prima delle scritture. Include sorgenti e destinazioni rename/add.
   Snapshot `Vec<u8>`: la prima versione String rompeva i file binari di
   destinazione; corretto senza cambiare il test preesistente. Non atomico e non
   traccia letture arbitrarie precedenti fatte dalla shell.

I nuovi comandi TUI e le descrizioni sono in slash_command/chatwidget/app_event;
le viste in `tui/src/app/continuity.rs`. Non sono state modificate le macchine a
stati del bottom pane; nessuna skill obbligatoria o subagente usato.

## Test realmente eseguiti

- Primo `cargo check -p codex-tui --tests`: passato prima di alcune ultime
  correzioni; successive compilazioni TUI lib test hanno validato le modifiche.
- `codex-protocol --lib continuity`: 3 passati; rieseguire per la nuova guardia
  sui nomi delle shell aggiunta successivamente.
- `codex-git-utils --lib fingerprint`: 1 passato.
- `codex-apply-patch --lib`: tutti 69 passati, dopo fix byte/binari.
- Core `compact::tests`: tutti 25 passati, inclusi 2 nuovi test selettivi e
  mock model che verifica che il suffisso non sia inviato al riassuntore.
- Core filtro `apply_patch`: 27 passati.
- Core `language_server`: 3 passati (frame, diagnostics stale, deny edits, drop).
- Core `runtime_evidence_and_context`: 1 passato con SQLite reale. La fixture
  standard core ha state_db=None: il test la sostituisce con un LocalThreadStore
  SQLite inizializzato e una riga metadata; non indebolire il codice produzione.
- Thread-store filtro `attachment`: 7 passati, incluso il nuovo test prima del
  primo turno e gli esistenti su lifecycle/cancellazione.
- TUI filtro `continuity_`: 2 passati (routing/argomenti compact).
- TUI filtro `temporary_structured_request`: 8 passati.
- **Ultimo TUI filtro `recap`: tutti 65 passati.** Verifica la nuova chat,
  l'allegato sorgente, il link destinazione e lo stato strutturato. Il precedente
  errore di persistenza è risolto. Un secondo fallimento era solo l'assert schema
  ancora fermo a `[summary,next_action]`: ora include state per handoff. La fixture
  restituisce HandoffState e controlla objective salvato.
- `git diff --check`: passato prima della rigenerazione schemi attualmente attiva.

Binari test osservati, utili per test mirati senza ricompilazioni non necessarie
(ricontrollare mtime/coerenza se il codice cambia):

```text
/Users/andrea/.lean-ctx/build-cache/cargo-target/debug/deps/codex_core-bfd528964cfd202b
/Users/andrea/.lean-ctx/build-cache/cargo-target/debug/deps/codex_tui-356bcfe9876a8160
/Users/andrea/.lean-ctx/build-cache/cargo-target/debug/deps/codex_thread_store-f2701501fa63b6ea
```

Nella sessione precedente al lavoro roadmap: filtro slash TUI 233 passati e
un problema preesistente di snapshot inline duplicato Daybreak, passato isolato.
Non dichiarare tutta la suite workspace verde. Warning preesistenti su atomics
deprecated, macro semicolons e grande unwind table del binario test macOS.

## Prossimi passi, in ordine

1. Controllare il job schemi e i log; terminare/riprendere generazione normale,
   SDK Python e config schema. Ispezionare la diff generata: deve rappresentare
   keepRecentTurns e language_servers, non lasciare file cancellati/transitori.
   Verificare se servano anche gli export sperimentali tramite il medesimo script
   con `--experimental` (writer ha percorso dedicato per precomputed exports).
2. Rieseguire protocol continuity per l'ultima guardia shell. Se utile, check
   `cargo check --locked -p codex-app-server --tests`: aggiunto parametro opzionale
   in vari initializer test app-server (compaction, guardian_v2, mcp_resource_origin).
   Non rilanciare intere suite già verdi senza modifiche o nuovi dubbi.
3. Formattazione solo file Rust modificati, usando rustfmt edition 2024 e
   `--config skip_children=true`. Stabile avvisa che imports_granularity richiede
   nightly; non cambiare toolchain per quello. `git diff --check` finale.
4. **Build CLI finale necessaria** dalla directory codex-rs, con env sopra:
   `cargo build --locked -p codex-cli --bin codex`.
   Il binario attualmente presente è una build PRECEDENTE, non certificata con
   queste ultime migliorie. Non consegnarlo come aggiornato prima della build.
5. Smoke test del binario nuovo `--version` e `--help`.
   Per provarlo: `/Users/andrea/.lean-ctx/build-cache/cargo-target/debug/codex --no-daemon`.
   `--no-daemon` evita il server installato vecchio. Non sovrascrivere installazioni
   globali senza richiesta. La versione package locale attesa è 0.0.0.
6. Aggiornare stato e validation log in `session-continuity-implementation.md`.
   La roadmap è già collegata al documento e docs/config.md espone i nuovi comandi.
   Rivedere la diff a livello architetturale e riportare i limiti reali.
7. Risposta finale italiana breve: capacità disponibili, test/build effettivi,
   comando di avvio, link alla documentazione. Nessun commit/push richiesto.

## Documentazione già consultata

Per LSP sono già stati eseguiti i tre comandi Context7 consentiti per la domanda:
library, docs repository Microsoft, docs specifica web LSP 3.17. Non ripeterli.
Fonte: https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification
UTF-16 di default, negoziazione encoding, version opzionale publishDiagnostics.
Le fonti Pi/OMP/Claude Code sono già nella roadmap: non rifare la ricerca prodotto.
