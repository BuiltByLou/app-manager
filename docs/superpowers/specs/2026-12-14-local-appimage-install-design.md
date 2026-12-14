# Instalar AppImages do disco

Data: 2026-12-14
Estado: à espera de aprovação
Âmbito: `app-manager` 0.0.9, `appmgr-core` + `appmgr-ui`

## Intenção e porquê

O App Manager já instala AppImages descarregados de uma release do GitHub, mas
não aceita um AppImage que a pessoa já tenha no disco (Downloads, pen, pasta
partilhada). O objectivo é escolher o ficheiro, copiá-lo para `~/Applications`
e deixá-lo integrado no lançador como qualquer outra app — usando o mesmo
método do [kem-a/AppManager](https://github.com/kem-a/AppManager): copiar o
AppImage para o perfil do utilizador, extrair o `.desktop` e o ícone que vêm
lá dentro, e reescrever `Exec`/`Icon` para apontarem para a cópia instalada.

O mesmo método passa a servir as instalações e actualizações do GitHub, para
haver uma única integração em vez de duas.

## Objectivos

- Instalar um AppImage local a partir de um botão na página de instalação.
- Copiar para `~/Applications` com um nome estável e legível, derivado do
  `Name` do `.desktop` embutido (fallback: nome do ficheiro).
- Criar `~/.local/share/applications/<nome>.desktop` com os campos úteis do
  `.desktop` embutido: `Name`, `Comment`, `Categories`, `Keywords`,
  `StartupWMClass`, `Terminal`, `NoDisplay`.
- Copiar o ícone embutido (`.DirIcon`, tema ou `pixmaps`) para
  `~/.local/share/icons/<nome>.<ext>` e apontar `Icon` para ele.
- Preservar os argumentos do `Exec` original, sem códigos de campo (`%f`,
  `%U`, …), com quoting correcto para caminhos com espaços.
- Reutilizar exactamente esta integração no fluxo GitHub (instalar e
  actualizar AppImage).
- Pedir confirmação antes de substituir uma instalação existente no mesmo
  caminho.
- Manter a limpeza existente a funcionar: o `.desktop` contém o caminho da
  imagem e o nome do ícone contém o stem da imagem.

## Não-objectivos (v1)

- Modo "extraído" em `~/Applications/.installed/<app>/`.
- `HOME`/`XDG_CONFIG_HOME` isolados por app.
- Instalações lado a lado numeradas (`App (2)`), sandbox, perfis AppHub.
- Actualizações zsync/`.upd_info`, AppImage type 1.
- Arrastar e largar o ficheiro na janela (fica para v2; o picker cobre o caso).
- Registar a app em `installed.json` ou ligá-la a um repositório.
- Apagar ou mover o ficheiro de origem: a instalação é uma cópia.
- Traduções para além do inglês (o projecto só tem `i18n/en`).
- Acções de desktop (`Desktop Action …`) e outras secções do `.desktop`.

## Anti-objectivos

- Executar `install.sh` ou qualquer script de terceiros; só corremos o próprio
  AppImage com `--appimage-extract`, como já acontece hoje.
- Deixar a app num estado meio instalado quando a inspecção falha: antes do
  commit nada em `~/Applications`, `~/.local/share/applications` ou
  `~/.local/share/icons` é tocado.
- Duplicar lógica de integração entre o fluxo local e o do GitHub.

## Restrições

- Rust edition 2024; `appmgr-core` continua sem dependências de runtime além
  de `serde`/`serde_json`. Nada de `tempfile` em runtime; testes podem criar
  directorias temporárias à mão.
- O file chooser vem do libcosmic e exige a feature `xdg-portal`
  (`ashpd`); o `xdg-desktop-portal` tem de estar a correr no desktop. O
  utilizador vê o erro do portal na página se não estiver.
- Formato de `Exec` segundo a especificação Desktop Entry: cada argumento
  entre aspas duplas, com `"`, `` ` ``, `$` e `\` escapados.
- A remoção/limpeza actual depende de: `Exec` conter o caminho absoluto da
  imagem instalada; o nome do ficheiro do ícone conter o stem da imagem.
- Não alterar a assinatura pública de `install_appimage(source, destination)`
  usada pela UI do GitHub.
- `--appimage-extract` é executado a partir de uma cópia com `chmod 755` em
  cache; nunca se alteram permissões do ficheiro de origem.

## Abordagens consideradas

**A. Port completo do kem-a/AppManager.** Instalação portátil e extraída,
numeração lado a lado, `HOME` isolado, sandbox, zsync. Dá paridade total, mas
traz muito estado novo (config por app, migração, perfis) e não é preciso para
o pedido: instalar AppImages que já estão no disco. Rejeitada por âmbito.

**B. Reutilizar a integração mínima actual, nome do ficheiro.** Copiar como
hoje, usar o stem do ficheiro como `Name` e um ícone genérico ou o maior PNG
encontrado. É a menor mudança, mas produz entradas feias
(`sonora-v0.45.0-x86_64`) e perde `Categories`, `Comment` e `StartupWMClass`,
que o `.desktop` embutido já traz. Rejeitada por qualidade.

**C. Integração completa, sem os modos extra.** Escolhida. Copiar para
cache com permissões, extrair uma vez, ler o `.desktop`/ícone embutidos,
calcular o destino a partir do `Name`, confirmar colisões e só então copiar
para `~/Applications` e escrever a integração. O fluxo GitHub passa a usar o
mesmo caminho, com o destino que já usa (`stable_appimage_path(repo)`).
Custo: um módulo novo e uma feature do libcosmic; ganho: nomes/ícones reais,
uma só implementação, testes no core.

## Desenho

### Fluxo do utilizador

1. A vista de instalação passa a chamar-se **Install apps** e mostra, abaixo
   do carregador de releases, um cartão **Install from a file** com o botão
   **Choose AppImage…**.
2. O botão abre o file chooser nativo (XDG portal) filtrado a `*.AppImage` e
   `*.appimage`. Cancelar não muda nada.
3. A escolha lança a inspecção em background: copia para cache, dá `chmod`,
   corre `--appimage-extract`, lê o `.desktop` e o ícone e calcula o destino.
   O estado da página mostra **Reading the AppImage…**.
4. Se o destino já existir, aparece um diálogo modal: *“`<Name>` is already
   installed at `<path>`. Replace it with the selected file?”* com
   **Replace** / **Cancel**. Cancelar descarta a cópia temporária.
5. O commit copia a imagem preparada para `~/Applications`, copia o ícone,
   escreve o `.desktop` e refresca as caches do desktop. A página mostra
   **`<Name>` was installed.** e recarrega o inventário.
6. A app aparece na lista como `AppImage`/Local. Não entra no registo de
   origens GitHub.

### Core: novo módulo `crates/appmgr-core/src/appimage.rs`

Responsabilidades: localizar e interpretar os ficheiros embutidos, preparar a
cópia, renderizar o `.desktop`, instalar ícone/entrada e limpar o staging.
`install.rs` mantém `install_appimage` como fachada e delega neste módulo.

```rust
pub struct BundledDesktop {
    pub name: String,
    pub comment: Option<String>,
    pub categories: Option<String>,
    pub keywords: Option<String>,
    pub startup_wm_class: Option<String>,
    pub terminal: bool,
    pub no_display: bool,
    pub icon: Option<String>,
    /// Argumentos do Exec original, sem o programa e sem códigos de campo.
    pub exec_args: Vec<String>,
}

pub struct LocalAppImageInstall {
    pub name: String,            // nome de apresentação
    pub target: PathBuf,         // ~/Applications/<stem>.AppImage
    pub desktop: BundledDesktop,
    pub icon_source: Option<PathBuf>,
    staging_dir: PathBuf,
    staged_image: PathBuf,
}

/// Prepara a instalação local sem tocar no perfil do utilizador.
pub fn inspect_local_appimage(source: &Path) -> Result<LocalAppImageInstall, String>;

/// Instala a cópia preparada e devolve o caminho final.
pub fn commit_local_appimage(plan: LocalAppImageInstall) -> Result<PathBuf, String>;

/// Fachada existente; passa a usar a mesma preparação/integração.
pub fn install_appimage(source: &Path, destination: &Path) -> Result<(), String>;
```

Funções internas testáveis (sem ler `HOME` do ambiente):

- `inspect_local_appimage_in(source: &Path, home: &Path) -> Result<LocalAppImageInstall, String>`
- `commit_local_appimage_in(plan, home: &Path) -> Result<PathBuf, String>`
- `stage_appimage(source, work_root) -> Result<StagedImage, String>`
- `find_bundled_desktop(root: &Path) -> Option<PathBuf>`
- `parse_bundled_desktop(text: &str) -> Option<BundledDesktop>`
- `find_bundled_icon(root: &Path, desktop: &BundledDesktop) -> Option<PathBuf>`
- `render_desktop_entry(desktop, installed_image: &Path, icon_name: &str) -> String`
- `stable_local_target(home: &Path, display_name: &str) -> PathBuf`
- `sanitize_app_name(input: &str) -> Option<String>`

`LocalAppImageInstall` tem `Drop` que apaga `staging_dir` (best effort); o
commit consome o plano. Assim, cancelar, fechar a app ou um erro a meio não
deixam lixo permanente em cache.

### Preparação (inspecção)

1. Validar que a origem existe, é um ficheiro regular e tem extensão
   `.AppImage`/`.appimage` (case-insensitive). Erro claro caso contrário.
2. Criar `~/.cache/app-manager/downloads/staging-<stem>-<nanos>/`, copiar a
   origem para lá como `payload.AppImage` e aplicar `0o755`.
3. Correr `payload.AppImage --appimage-extract` com `current_dir` no staging.
   Falha: devolver o último `stderr` útil e limpar o staging. Isto cobre
   ficheiros que não são AppImage type 2.
4. Localizar `squashfs-root` (`squashfs-root/`). Procurar `.desktop` por esta
   ordem: `.desktop` na raiz do `squashfs-root`, depois
   `usr/share/applications/*.desktop`. Entre candidatos, preferir um que tenha
   chaves `X-AppImage-*`, depois um que não tenha `NoDisplay=true`; empate:
   ordem alfabética. Sem candidato: metadados mínimos (nome = stem da origem,
   sem argumentos, ícone genérico) — um AppImage sem `.desktop` continua a
   poder ser instalado.
5. Extrair `Name` (obrigatório; sem ele usa o stem), `Comment`, `Categories`,
   `Keywords`, `StartupWMClass`, `Terminal`, `NoDisplay`, `Icon` e `Exec` da
   secção `[Desktop Entry]` apenas. `Exec`: separar o programa dos argumentos
   respeitando aspas e escapes, remover o programa e os tokens que sejam
   códigos de campo (`%f %F %u %U %i %c %k`); guardar os restantes verbatim
   (`--no-sandbox`, `"duas palavras"`).
6. Nome de apresentação = `Name` (ou stem). Caminho final =
   `stable_local_target(home, nome)`: `~/Applications/<sanitized>.AppImage`,
   onde o sanitize remove controlos, troca `/`, `\` e separadores por `-`,
   colapsa espaços e usa o mesmo conjunto seguro do `stable_appimage_path`
   (alfanuméricos Unicode, `-`, `_`, `.`; resto `-`). Vazio → `app`.
7. Ícone: preferir `.DirIcon`; depois a maior imagem `png/svg/xpm` em
   `usr/share/icons`; depois `usr/share/pixmaps`; por fim procurar pelo
   basename do `Icon` do `.desktop`. Determinar a extensão pelo nome ou pela
   assinatura (PNG `\x89PNG`, SVG com `<svg`, XPM com `/* XPM */`). Sem
   ícone: `None` e a entrada usa `application-x-executable`.
8. Devolver o plano (destino, metadados, caminho do ícone, staging).

### Commit

1. Recusar se o caminho canónico da origem for igual ao destino
   (a app já está em `~/Applications`; mensagem própria).
2. Garantir `~/Applications`; copiar `staged_image` para
   `<target>.part` no mesmo sistema de ficheiros, `chmod 755`, e `rename`
   sobre o destino (substituição atómica). Em erro, apagar o `.part`.
3. Garantir `~/.local/share/icons`; remover `<stem>.{png,svg,xpm}`
   anteriores; copiar o ícone para `<stem>.<ext>` (se houver). Ficheiro de
   ícone e nome em `Icon` usam o stem do destino.
4. Garantir `~/.local/share/applications`; escrever `<stem>.desktop` com
   `render_desktop_entry`.
5. `update-desktop-database ~/.local/share/applications` e
   `gtk-update-icon-cache ~/.local/share/icons` (falhas ignoradas, como hoje).
6. Limpar o staging e devolver o destino.

### Regras do `.desktop` reescrito

| Campo | Regra |
| --- | --- |
| `Type` | `Application` |
| `Name` | `Name` embutido (nome de apresentação) |
| `Comment` | copiado, se existir |
| `Exec` | caminho absoluto do destino + argumentos guardados, cada token entre aspas duplas |
| `Icon` | `<stem do destino>` se o ícone foi copiado; senão o `Icon` embutido se for um nome de tema simples; senão `application-x-executable` |
| `Categories` | copiado; se faltar, `Utility;`; garante `;` final |
| `Keywords` | copiado; garante `;` final |
| `StartupWMClass` | copiado, se existir |
| `Terminal` | `true`/`false` do embutido |
| `NoDisplay` | `true` só se o embutido o tiver |
| Remover | `TryExec`, `DBusActivatable`, `Actions` e outras secções/acções |

Sem acção **Uninstall** na entrada: a remoção continua a ser feita pela app,
que já sabe apagar imagem + entrada + ícone.

### UI (`crates/appmgr-ui`)

- `Cargo.toml`: `libcosmic` ganha a feature `xdg-portal`. O `Cargo.lock` muda
  (ashpd/rfd); é esperado.
- `Message` novos:
  - `ChooseLocalAppImage`
  - `LocalAppImageChosen(Result<Option<PathBuf>, String>)`
  - `LocalAppImageInspected(Result<LocalAppImageInstall, String>)`
  - `ConfirmLocalAppImage`
  - `LocalAppImageInstalled(Result<PathBuf, String>)`
- `Dialog` novo: `LocalAppImage { plan: LocalAppImageInstall }` com o texto de
  substituição; `ConfirmLocalAppImage` fecha o diálogo, lança o commit em
  `Task::perform` e volta a carregar o inventário no sucesso. `CancelDialog`
  fecha e o `Drop` limpa o staging.
- O file chooser corre em `Task::perform`:
  `cosmic::dialog::file_chooser::open::Dialog::new().title(...).filter(FileFilter::new(...).glob("*.AppImage").glob("*.appimage")).open_file().await`;
  `Err(Cancelled)` → `Ok(None)`; URL convertido com `to_file_path()`.
- Estado da página: reutiliza `maint_working` e `maint_status`; o botão local
  fica desactivado enquanto há trabalho. Erros de inspecção/instalação vão
  para `maint_status`.
- Se o destino já existir, guardar o plano no diálogo. Se não, commit
  imediato.
- Não se chama `Registry` para instalações locais; só se recarrega o
  inventário. A app fica `Origin::AppImage`, como qualquer AppImage em
  `~/Applications`.

### i18n (`i18n/en/app_manager.ftl`)

- `nav-maintainer = Install apps` (a página deixa de ser só GitHub).
- `maint-local-title = Install from a file`
- `maint-local-caption = Choose an AppImage you already have. It is copied to ~/Applications and added to the launcher.`
- `maint-local-choose = Choose AppImage…`
- `maint-local-filter = AppImage`
- `maint-local-reading = Reading the AppImage…`
- `maint-local-installing = Installing { $name }…`
- `maint-local-installed = { $name } was installed.`
- `maint-local-replace-title = Replace installed app`
- `maint-local-replace-body = { $name } is already installed at { $path }. Replace it with the selected file?`
- `maint-local-replace = Replace`
- `maint-local-cancel = Cancel`

Mensagens do core (extensão inválida, extracção falhou, já está em
`~/Applications`) ficam em inglês, como as restantes mensagens do core.

### Erros e casos-limite

- Ficheiro inexistente/não regular/extensão errada → erro antes de copiar.
- `--appimage-extract` falha (não é AppImage type 2, corrompido) → último
  `stderr` no estado; staging apagado.
- AppImage sem `.desktop` → instala com nome do ficheiro e ícone genérico.
- AppImage sem ícone → `application-x-executable`.
- Destino já existe → diálogo de substituição; cancelar não toca em nada.
- Origem já é o destino → erro “already installed in ~/Applications”.
- Nome com `/`, `\`, caracteres de controlo ou vazio → sanitizado; nunca
  escapa de `~/Applications`.
- AppImage type 1 → erro de extracção, sem instalação parcial.
- Portal indisponível → erro do chooser no estado; a app continua utilizável.
- Substituição com ícone de extensão diferente → ícones antigos
  `png/svg/xpm` do mesmo stem são removidos antes de copiar o novo.

### Testes

Testes unitários no core, com `HOME` injectado nas variantes `*_in` e
fixtures construídas em directorias temporárias próprias (sem `tempfile`):

1. `find_bundled_desktop` prefere a raiz e cai para `usr/share/applications`.
2. `parse_bundled_desktop` lê `Name`, `Comment`, `Categories`, `Keywords`,
   `Terminal`, `StartupWMClass` e `Exec` com aspas.
3. Códigos de campo são removidos e flags como `--no-sandbox` preservadas.
4. `render_desktop_entry` cita caminho/argumentos com espaços e escapa `"`,
   `` ` ``, `$`, `\`; inclui `Categories=...;` e não inclui `TryExec`/
   `DBusActivatable`/`Actions`.
5. Fallback de nome para o stem quando falta `Name`.
6. Sanitização de `/`, `\`, controlos, espaços e nome vazio.
7. Ícone `.DirIcon` sem extensão é detectado por assinatura e copiado como
   `.png`; `usr/share/pixmaps` serve de fallback.
8. `inspect_local_appimage_in` com uma árvore `squashfs-root` falsa calcula o
   destino correcto e não escreve fora do staging.
9. `commit_local_appimage_in` com `home` temporário cria a imagem (755), a
   entrada e o ícone, e o `Exec` contém o caminho final.
10. `install_appimage(source, destination)` usa os metadados embutidos no
    fluxo GitHub e mantém `appimage_integration_paths` a encontrar a entrada e
    o ícone.
11. Regressão dos testes existentes de `install.rs`.

Verificação manual (Pop!_OS/COSMIC):

1. Instalar um AppImage real de `~/Downloads`; conferir ficheiro, entrada,
   ícone e arranque pelo lançador.
2. Nome com espaços; confirmar que `Exec` e `Icon` funcionam.
3. Reinstalar o mesmo → diálogo; cancelar não altera; substituir não duplica
   ícone nem entrada.
4. Ficheiro falso com extensão `.AppImage` → erro, nada criado.
5. Remover a app instalada localmente pela app → imagem no lixo e vestígios
   (entrada + ícone) detectados.
6. Instalar/actualizar um AppImage pelo GitHub → continua a funcionar e usa o
   `Name` embutido.

Comandos: `cargo test --workspace`, `cargo check --workspace` e
`cargo build --release -p appmgr`.

## Documentação

Actualizar o bullet “O que faz” do `README.md` com a instalação de AppImages
do disco. `PRD.md`/`ROADMAP.md` ficam como estão: a FR-34 já cobre instalar
AppImage com integração no menu e ícone; este trabalho é a concretização dessa
promessa para ficheiros locais.

## Decisões deixadas ao builder

- Nomes exactos dos helpers internos e divisão entre `appimage.rs` e
  `install.rs`, desde que a API pública acima se mantenha.
- Heurística fina para escolher entre vários `.desktop` embutidos (além das
  regras indicadas) e para detectar assinaturas de ícone.
- Texto exacto das mensagens de erro do core e formatação do estado.
- Estrutura dos testes e nomes das fixtures.
- Se o botão local aparece antes ou depois do carregador GitHub dentro da
  mesma página (o desenho assume: GitHub primeiro, cartão local abaixo).

## Riscos

- **Portal em falta/desactualizado:** o chooser falha; mensagem clara e sem
  crash. Alternativa futura: feature `rfd`.
- **`.desktop` embutido mentiroso** (nome genérico, `Exec` estranho): usamos
  apenas metadados; o Exec é substituído pelo caminho instalado, por isso não
  executamos caminhos internos inválidos.
- **AppImage que só funciona montado:** extrair não muda o lançamento (o
  ficheiro final é o AppImage copiado, não a árvore extraída); comportamento
  igual ao fluxo GitHub actual.
- **Colisão com uma instalação GitHub do mesmo projecto** com destino
  diferente: podem coexistir duas cópias; a UI de remoção mostra-as e o
  utilizador escolhe. Resolver isso exigiria heurísticas de identidade que
  ficam fora da v1.
- **Custo de cópia/extracción** para AppImages grandes: acontece uma vez na
  inspecção; o commit reutiliza a cópia preparada em vez de voltar a copiar a
  origem.
