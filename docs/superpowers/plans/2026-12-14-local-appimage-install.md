# Instalar AppImages do disco — plano de implementação

> **Para quem executa:** segue as tarefas por ordem. Cada tarefa fecha com
> testes verdes antes da seguinte. Não saltes a verificação.

**Goal:** instalar um AppImage que já está no disco, copiando-o para
`~/Applications` e criando entrada de launcher + ícone a partir dos metadados
embutidos, com o mesmo caminho de integração usado pelo fluxo GitHub.

**Architecture:** um módulo novo `appmgr-core::appimage` prepara a instalação
em cache (cópia, `--appimage-extract`, parse de `.desktop`/ícone) e só toca no
perfil do utilizador no commit. `install.rs` mantém
`install_appimage(source, destination)` como fachada para o GitHub. A UI ganha
um file picker libcosmic (`xdg-portal`), um diálogo de substituição e o botão
na página de instalação.

**Tech Stack:** Rust edition 2024, `appmgr-core` (serde apenas), `appmgr-ui`
(libcosmic git, i18n-embed), desktop entry spec.

**Spec:** `docs/superpowers/specs/2026-12-14-local-appimage-install-design.md`

**Decisões do builder check (vinculativas):**

1. **Ownership:** um commit local remove a entrada
   `appimage:<target>` do `installed.json`, para a app deixar de aparecer como
   gerida pelo GitHub. O fluxo GitHub recusa instalar num caminho que já
   exista e não esteja registado para esse repositório; nunca faz overwrite
   silencioso de um ficheiro local.
2. **Leftovers:** para `Origin::AppImage`, usar só o stem do caminho como
   needle e exigir nome de ícone exactamente `<stem>.<ext>`; não usar nome de
   apresentação, slug nem primeira palavra. Isto evita apagar `~/.config/cosmic`
   por causa de `Name=COSMIC Files`.
3. **`Exec`:** tokenizer com aspas/escapes; remove `env`, atribuições e
   opções do `env`, e só depois o programa. Preserva os restantes argumentos
   verbatim e re-quota-os.
4. **Sanitizer:** o fluxo local usa alfanuméricos Unicode; o
   `stable_appimage_path` do GitHub fica byte-for-byte como está (ASCII) para
   não migrar instalações existentes.
5. **Staging:** `drop` limpa no caminho normal, mas cada inspecção começa por
   remover directorias `staging-*` antigas em cache (SIGKILL/crash/reboot).
   A app é de janela única, por isso a varredura não apanha trabalho activo.

**Global Constraints:**

- Nenhuma dependência nova em `appmgr-core`.
- `install_appimage(source: &Path, destination: &Path) -> Result<(), String>`
  mantém assinatura e comportamento público.
- Não alterar permissões do ficheiro de origem; só da cópia em cache.
- Antes do commit, nada em `~/Applications`, `~/.local/share/applications`
  ou `~/.local/share/icons` é tocado.
- Nada de `tempfile`; fixtures com directorias próprias em
  `std::env::temp_dir()`.
- `~/.local/share/applications/<stem>.desktop` contém o caminho final no
  `Exec`; `~/.local/share/icons/<stem>.<ext>` contém o stem exacto.

**Review Focus:** fuga de caminhos no sanitizer, quoting do `Exec`, remoção
dos ícones antigos, colisão local/GitHub, limpeza de staging em erro, e não
regressão dos testes de `install.rs`.

---

## Tarefa 1 — Metadados embutidos: parse, Exec e render

**Files:**
- Create: `crates/appmgr-core/src/appimage.rs`
- Modify: `crates/appmgr-core/src/lib.rs` (adicionar `pub mod appimage;`)
- Modify: `crates/appmgr-core/src/desktop.rs` (expor
  `pub(crate) fn strip_field_codes` se for reutilizado; caso contrário manter
  o tokenizer novo no módulo)

**Interfaces:**
- `pub struct BundledDesktop { name, comment, categories, keywords, startup_wm_class, terminal, no_display, icon, exec_args }`
- `pub fn parse_bundled_desktop(text: &str) -> Option<BundledDesktop>`
- `fn split_exec_tokens(exec: &str) -> Option<Vec<String>>`
- `fn exec_arguments(exec: &str) -> Vec<String>`
- `fn quote_exec_arg(arg: &str) -> String`
- `pub fn render_desktop_entry(desktop: &BundledDesktop, installed_image: &Path, icon_name: &str) -> String`

- [ ] **Passo 1: escrever testes que falham** em `appimage.rs` para:
  - `Name`, `Comment`, `Categories`, `Keywords`, `StartupWMClass`,
    `Terminal=true`, `Exec` com `"duas palavras"` e `%U`.
  - `env FOO=1 /path/AppRun --no-sandbox %F` → args
    `["--no-sandbox"]`.
  - Códigos de campo isolados (`%f`, `%U`, `%%`) removidos; `--no-sandbox`
    preservado.
  - `render_desktop_entry` inclui `Exec="…/Aplicação Fixe.AppImage"
    "--flag"`, escapa `"`, `` ` ``, `$`, `\`; `Categories=Utility;` quando
    falta; não inclui `TryExec`, `DBusActivatable` nem `Actions`.
- [ ] **Passo 2: correr e ver falhar**
  `cargo test -p appmgr-core appimage`
- [ ] **Passo 3: implementar mínimo**:
  - parse só de `[Desktop Entry]`; ignorar `NoDisplay=true`? Não: guardar
    `no_display` e decidir na selecção do candidato. `Type` diferente de
    `Application` ou `Hidden=true` → `None`.
  - tokenizer com `in_quotes` e escape; aspas não incluídas no token.
  - `exec_arguments`: se o primeiro token for `env` ou terminar em `/env`,
    saltar tokens de opção (`-…`) e `NAME=value`; o primeiro token restante é
    o programa e é descartado; devolver o resto.
  - `quote_exec_arg`: envolver em `"`, prefixar `\` a `"`, `` ` ``, `$`, `\`.
  - `render_desktop_entry`: `Type=Application`, `Name`, opcionais,
    `Exec=quote(image) + args`, `Icon`, `Terminal`, `NoDisplay` só se true;
    `Categories` fallback `Utility;`; garantir `;` final em Categories/Keywords.
- [ ] **Passo 4: correr** `cargo test -p appmgr-core appimage` — verde.
- [ ] **Passo 5: commit**
  `git add crates/appmgr-core/src/{appimage.rs,lib.rs,desktop.rs} && git commit -m "Parse bundled AppImage desktop metadata"`

## Tarefa 2 — Preparação: staging, extracção, destino e ícone

**Files:**
- Modify: `crates/appmgr-core/src/appimage.rs`
- Modify: `crates/appmgr-core/src/install.rs` (helpers de cache ficam
  públicos; `cache_dir`/`applications_dir` já são)

**Interfaces:**
- `pub struct LocalAppImageInstall { name, target, desktop, icon_source, staging_dir, staged_image, source }`
- `impl Drop for LocalAppImageInstall` (remove `staging_dir` best effort)
- `pub fn inspect_local_appimage(source: &Path) -> Result<LocalAppImageInstall, String>`
- `fn inspect_local_appimage_in(source: &Path, home: &Path) -> Result<LocalAppImageInstall, String>`
- `fn prepare_appimage(source: &Path) -> Result<LocalAppImageInstall, String>`
- `fn sweep_stale_staging()`
- `fn find_bundled_desktop(root: &Path) -> Option<PathBuf>`
- `fn find_bundled_icon(root: &Path, desktop: &BundledDesktop) -> Option<PathBuf>`
- `fn icon_extension(path: &Path) -> Option<&'static str>`
- `pub fn sanitize_app_name(input: &str) -> Option<String>`
- `fn stable_local_target(home: &Path, display_name: &str) -> PathBuf`

- [ ] **Passo 1: testes que falham** para:
  - `find_bundled_desktop`: raiz ganha a `usr/share/applications`; candidato
    com `X-AppImage-*` ganha; `NoDisplay=true` perde para visível; empate
    alfabético.
  - `sanitize_app_name("/", "..", controlos, vazio)` → `None`/`app`;
    `"Aplicação Fixe"` → `"Aplicação-Fixe"`; `"a/b\\c"` sem separadores.
  - `stable_local_target` termina em `Applications/Aplicação-Fixe.AppImage`.
  - fixture `squashfs-root/` com `.desktop` e `.DirIcon` PNG sem extensão:
    `inspect_local_appimage_in` calcula `target`, detecta `.png`, não escreve
    em `home` antes do commit.
  - extensão inválida (`.txt`) → erro antes de criar staging.
- [ ] **Passo 2: correr e ver falhar** `cargo test -p appmgr-core appimage`
- [ ] **Passo 3: implementar**:
  - `sweep_stale_staging`: ler `cache_dir()`, remover directorias cujo nome
    começa por `staging-`; erros ignorados.
  - staging = `cache_dir()/staging-<pid>-<nanos>`; copiar origem para
    `payload.AppImage`; `set_permissions(0o755)`.
  - correr `payload.AppImage --appimage-extract` com `current_dir(staging)`;
    em falha devolver `stderr` (última linha não vazia) e limpar.
  - `root = staging/squashfs-root`; validar que existe.
  - escolher `.desktop`: recolher `root/*.desktop` e
    `root/usr/share/applications/*.desktop`, ordenar; preferir conteúdo com
    `X-AppImage-`, depois `NoDisplay` falso, depois nome; parse; primeiro
    válido. Sem candidato: `BundledDesktop` mínimo com name = stem da origem,
    `exec_args` vazio, `terminal=false`.
  - nome = `desktop.name` não vazio, senão stem da origem.
  - ícone: `.DirIcon`; maior ficheiro png/svg/xpm sob `usr/share/icons`
    (recursivo); maior sob `usr/share/pixmaps`; por fim basename de
    `desktop.icon` procurado nas mesmas árvores. `icon_extension` usa sufixo
    ou assinatura (`\x89PNG`, `<svg`/`<?xml`, `/* XPM */`).
  - `LocalAppImageInstall.target = stable_local_target(home, &name)`.
- [ ] **Passo 4: correr** `cargo test -p appmgr-core appimage` — verde.
- [ ] **Passo 5: commit**
  `git add crates/appmgr-core/src/appimage.rs && git commit -m "Prepare local AppImage installs in cache"`

## Tarefa 3 — Commit e fachada GitHub

**Files:**
- Modify: `crates/appmgr-core/src/appimage.rs`
- Modify: `crates/appmgr-core/src/install.rs` (substituir o corpo de
  `install_appimage` e remover os helpers de extracção que ficaram no módulo)

**Interfaces:**
- `pub fn commit_local_appimage(plan: LocalAppImageInstall) -> Result<PathBuf, String>`
- `fn commit_local_appimage_in(plan: &LocalAppImageInstall, home: &Path) -> Result<PathBuf, String>`
- `pub fn install_appimage(source: &Path, destination: &Path) -> Result<(), String>`
- `fn inspect_appimage_into(source: &Path, target: &Path) -> Result<LocalAppImageInstall, String>`

- [ ] **Passo 1: testes que falham** para:
  - `commit_local_appimage_in` num `home` temporário: imagem final existe e
    é 755; `.desktop` em `applications/<stem>.desktop`; `Exec` contém o
    caminho final; ícone em `icons/<stem>.png`; `appimage_integration_paths`
    encontra os três.
  - substituição remove ícones antigos `.svg`/`.xpm` do mesmo stem e não
    duplica `.desktop`.
  - origem igual ao target → erro `"already installed in ~/Applications"`,
    sem escrever.
  - `install_appimage` com destino explícito usa `Name` embutido e cria a
    entrada com o destino do GitHub.
- [ ] **Passo 2: correr e ver falhar**
  `cargo test -p appmgr-core appimage install`
- [ ] **Passo 3: implementar**:
  - `commit`: canonicalizar origem e target; se iguais → erro. Criar parent,
    copiar `staged_image` para `<stem>.part`, chmod 755, `rename` atómico;
    em erro apagar `.part`.
  - remover `icons/<stem>.{png,svg,xpm}` antes de copiar o novo; `icon_name`
    = stem se copiou, senão `desktop.icon` se for nome simples
    (`[A-Za-z0-9._-]+`), senão `application-x-executable`.
  - escrever `applications/<stem>.desktop.tmp` e `rename`.
  - correr `update-desktop-database` e `gtk-update-icon-cache -q -t -f`
    ignorando falhas.
  - `install_appimage`: `inspect_appimage_into(source, destination)` +
    `commit`; mantém `Ok(())`.
  - apagar de `install.rs` os helpers de extracção/ícone que passaram para
    `appimage.rs`; manter `stable_appimage_path`, `appimage_integration_paths`,
    `cache_dir`, `applications_dir` e os testes que continuam válidos.
- [ ] **Passo 4: correr** `cargo test -p appmgr-core` — verde.
- [ ] **Passo 5: commit**
  `git add crates/appmgr-core/src/{appimage.rs,install.rs} && git commit -m "Install AppImages through embedded desktop metadata"`

## Tarefa 4 — UI: picker, diálogo e estado

**Files:**
- Modify: `crates/appmgr-ui/Cargo.toml` (feature `xdg-portal`)
- Modify: `crates/appmgr-ui/src/main.rs`
- Modify: `crates/appmgr-ui/i18n/en/app_manager.ftl`

**Interfaces:**
- `Message::{ChooseLocalAppImage, LocalAppImageChosen(Result<Option<PathBuf>, String>), LocalAppImageInspected(Result<LocalAppImageInstall, String>), ConfirmLocalAppImage, LocalAppImageInstalled(Result<PathBuf, String>)}`
- `Dialog::LocalAppImage { plan: LocalAppImageInstall }`
- `async fn choose_appimage() -> Result<Option<PathBuf>, String>`

- [ ] **Passo 1: testes/verificação de compilação primeiro** — adicionar as
  variantes e um `todo!()` no handler; `cargo check -p appmgr-ui` deve falhar
  por `todo!` só em runtime, não por tipos. (Não há testes de UI; a
  verificação é compilação + os testes do core.)
- [ ] **Passo 2: implementar `choose_appimage`** com
  `cosmic::dialog::file_chooser::open::Dialog::new()`
  `.title(fl!("maint-local-choose"))`
  `.filter(FileFilter::new(fl!("maint-local-filter")).glob("*.AppImage").glob("*.appimage"))`
  `.open_file().await`; `Error::Cancelled` → `Ok(None)`; `response.url().to_file_path()`.
- [ ] **Passo 3: handlers**:
  - `ChooseLocalAppImage`: ignorar se `maint_working`; `maint_working=true`,
    status vazio; `Task::perform(choose_appimage(), LocalAppImageChosen)`.
  - `LocalAppImageChosen(Ok(None))` → `maint_working=false`, sem mudar nada.
  - `Ok(Some(path))` → status `maint-local-reading`;
    `Task::perform(inspect_local_appimage(&path), LocalAppImageInspected)`.
  - `Err(error)` → `maint_working=false`, status = error.
  - `LocalAppImageInspected(Ok(plan))` → `maint_working=false`; se
    `plan.target.exists()` → `dialog = Some(Dialog::LocalAppImage{plan})`;
    senão commit imediato (ver abaixo).
  - `Err(error)` → status = error.
  - `ConfirmLocalAppImage`: retirar o plano do diálogo; status
    `maint-local-installing` com `name`; `maint_working=true`;
    `Task::perform(async move { commit_local_appimage(plan) }, LocalAppImageInstalled)`.
  - `LocalAppImageInstalled(Ok(path))`: `maint_working=false`; status
    `maint-local-installed`; remover `appimage:<path>` do `Registry` e
    guardar se existia (detach); recarregar `Registry` e inventory
    (`load_inventory()`), como `AssetInstalled`.
  - `Err(error)` → status = error, `maint_working=false`.
  - `CancelDialog` já fecha; o `Drop` do plano limpa o staging.
- [ ] **Passo 4: diálogo** em `removal_dialog()`:
  `Dialog::LocalAppImage { plan }` → título `local-appimage-replace-title` se
  `plan.target.exists()`, senão `local-appimage-title`; body com nome e
  caminho; primary `Replace`/`Install`; secondary `Cancel` com
  `Message::CancelDialog`.
- [ ] **Passo 5: página** — abaixo do cartão GitHub:
  cartão `Install from a file` com caption e botão
  `Choose AppImage…` (desactivado quando `maint_working`);
  `nav-maintainer = Install apps`.
- [ ] **Passo 6: i18n** — adicionar as chaves do spec; manter todas as
  existentes.
- [ ] **Passo 7: commit**
  `git add crates/appmgr-ui && git commit -m "Choose and install local AppImages from the UI"`

## Tarefa 5 — Ownership GitHub/local e leftovers precisos

**Files:**
- Modify: `crates/appmgr-ui/src/main.rs` (`install_asset`, `apply_update`)
- Modify: `crates/appmgr-core/src/leftovers.rs`

**Interfaces:**
- `fn github_destination_is_free(registry: &Registry, repo: &Repo, target: &Path) -> bool`
- `find_appimage_integration` passa a exigir nome de ícone exacto.

- [ ] **Passo 1: testes que falham** em `leftovers.rs`:
  - AppImage `Name=COSMIC Files`, imagem `.../COSMIC Files.AppImage`, com
    `~/.config/cosmic/` e `~/.local/share/icons/other-cosmic.png` presentes →
    nenhum leftover desses.
  - `.desktop` cujo `Exec` contém o caminho e `icons/COSMIC Files.png` →
    ambos detectados.
- [ ] **Passo 2: implementar**:
  - Em `find_leftovers`, para `Origin::AppImage` só adicionar o needle do
    basename do id (não `app.name` nem `package`).
  - `collect_icons`: em vez de `name.contains(stem)`, aceitar
    `name == stem` ou `name.starts_with(&format!("{stem}."))` (case-insensitive).
- [ ] **Passo 3: guarda GitHub** em `install_asset`: carregar `Registry`
  antes de instalar; se `target.exists()` e não existir entrada para
  `appimage:<target>` com `repo == repo.slug()`, devolver
  `"{target} already exists and is not managed by this repository"`.
  `apply_update` mantém o comportamento actual (o caminho é gerido).
- [ ] **Passo 4: correr** `cargo test -p appmgr-core leftovers appimage install`
- [ ] **Passo 5: commit**
  `git add crates/appmgr-core/src/leftovers.rs crates/appmgr-ui/src/main.rs && git commit -m "Keep local AppImages separate from GitHub ownership"`

## Tarefa 6 — Documentação e verificação final

**Files:**
- Modify: `README.md`
- Modify: `docs/superpowers/specs/2026-12-14-local-appimage-install-design.md`
  (Estado: implementado)

- [ ] **Passo 1:** adicionar ao bullet “O que faz”:
  “Instalar um AppImage que já está no disco, com o `.desktop` e o ícone
  embutidos.”
- [ ] **Passo 2:** correr
  `cargo fmt --all -- --check`,
  `cargo test --workspace`,
  `cargo check --workspace`.
- [ ] **Passo 3:** build real com o helper heavy:
  `cargo build --release -p appmgr`.
- [ ] **Passo 4:** smoke manual (se houver AppImage em `~/Downloads`):
  instalar, confirmar ficheiro/entrada/ícone, reinstalar e cancelar, remover
  pela app e confirmar leftovers; instalar um AppImage GitHub e confirmar
  que continua a usar o nome embutido.
- [ ] **Passo 5: commit**
  `git add README.md docs/superpowers && git commit -m "Document local AppImage installs"`

---

## Self-review

- Cobertura do spec: picker (T4), staging/extracção (T2), parse/Exec/render
  (T1), commit/ícones (T3), GitHub reutiliza (T3), colisões (T4/T5),
  leftovers (T5), docs (T6).
- Tipos: `LocalAppImageInstall` é `Clone` para caber em `Message`; o `Drop`
  remove o staging de forma idempotente.
- Riscos cobertos: sanitizer não escapa de `~/Applications` (T2); quoting
  (T1); ícones antigos (T3); overwrite GitHub (T5); staging órfão (T2).
- Fora da v1, como no spec: modo extraído, HOME isolado, side-by-side,
  zsync, sandbox, type 1, drag-and-drop.
