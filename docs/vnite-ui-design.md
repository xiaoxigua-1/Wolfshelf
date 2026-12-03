# Vnite UI 設計文件(Layout 分析)

> 分析對象:[ximu3/vnite](https://github.com/ximu3/vnite) v4.15.0(main branch)
> 來源:`src/renderer/src/`(Electron renderer,React 19 + TypeScript)
> 用途:作為 Wolfshelf 的 UI 佈局參考

---

## 1. 技術棧總覽

| 層面 | 採用方案 |
|---|---|
| 框架 | Electron + React + TypeScript(electron-vite) |
| 路由 | TanStack Router(hash history,支援 scroll restoration) |
| 狀態 | Zustand(每個頁面/元件有自己的 `store.ts`) |
| 樣式 | Tailwind CSS v4(`@theme inline`)+ shadcn/ui(Radix) |
| 圖示 | Iconify `icon-[mdi--*]` class(Material Design Icons) |
| 虛擬化 | `@tanstack/react-virtual`(海報牆)、自訂列表虛擬化 |
| 圖表 | recharts(包在 shadcn `ChartContainer`) |
| 拖放 | `@atlaskit/pragmatic-drag-and-drop` |
| 動畫 | `@react-spring/web` + CSS keyframes(fadeIn/scaleIn) |
| 通知 | sonner(`Toaster` 掛在 RootLayout) |
| i18n | react-i18next(6 語系) |

元件庫:`components/ui/` 內有約 49 個 shadcn 風格元件,除標準款外還有自製的
`game-image`(附 NSFW blur/fallback)、`cross-fade-image`、`image-viewer`、
`nav`(路由 NavLink 封裝)、`separator-dashed`、`markdown-renderer`、`hotkey-setting` 等。

---

## 2. 全局佈局(App Shell)

`layouts/RootLayout.tsx`:

```
┌──────────────────────────────────────────────────────────────┐
│ w-screen h-screen overflow-hidden                            │
│ ┌──────┬───────────────────────────────────────────────────┐ │
│ │      │ Titlebar(50px,視窗拖曳區 + 視窗控制鈕)          │ │
│ │ Side │───────────────────────────────────────────────────│ │
│ │ bar  │                                                   │ │
│ │ 56px │              <Outlet />(路由內容)               │ │
│ │      │                                                   │ │
│ └──────┴───────────────────────────────────────────────────┘ │
│ (背景:Light 玻璃擬態層,固定在所有內容之下)                │
└──────────────────────────────────────────────────────────────┘
```

- 最外層 `flex flex-row`:左 Sidebar(固定 56px)+ 右側 `flex flex-col`(Titlebar 50px + 內容 `flex-1`)。
- **背景層 `Light`**(`pages/Light.tsx`)獨立於內容之外,absolute 鋪滿全視窗:
  - 一般頁面:自訂背景圖(暗/亮各一張,`background-dark.webp` / `background-light.webp`)。
  - 遊戲詳情頁:切換成該遊戲的背景圖,並隨內容捲動做**視差 + 淡出**。
  - 圖片之上蓋一層玻璃:`bg-background/[var(--glass-opacity)]` + `backdrop-blur-[var(--glass-blur)]`。
    預設值:暗色 blur 130px / opacity 0.3;亮色 blur 130px / opacity 0.9。
  - 因此**所有面板背景都是透明的**(`bg-transparent`),顏色由玻璃層統一提供。
- 全局掛載的 Dialog/Overlay:`GameAdder`、`GameBatchAdder`、`Importer`、
  `GameMetadataUpdaterDialog`、`UpdateDialog`、`LogDialog`、`Toaster`。
- 備份時全螢幕黑色遮罩 `bg-black/80 z-[999]`(視窗控制鈕 z-[1000] 保持可點)。
- 首次啟動有 `Setup` 引導精靈。

### 路由表(`app/router.tsx`)

```
/                      → redirect /library/home
/library               → Library 佈局(左列表 + 右 Outlet)
  /home                → Showcase(最近遊玩 + 收藏 + 全部遊戲)
  /collections         → CollectionPage(收藏集卡片牆)
  /collections/$id     → CollectionGames
  /games/$gameId/$groupId → Game(遊戲詳情)
/record?tab&date&year  → Record(遊玩統計)
/config                → Config(設定)
/scanner               → GameScannerManager(掃描器)
/transformer           → TransformerManager(轉檔器)
/plugin                → Plugin
/database-inspector    → DatabaseInspector(+ /games/$gameId)
/icon, /logo           → 獨立視窗用的品牌圖頁
```

每個路由都掛 `errorComponent`(RouteContentErrorFallback),單頁崩潰不拖垮整個 app。

---

## 3. Sidebar(主導航,56px)

`components/Sidebar.tsx`。極簡 icon-only 直欄,`justify-between` 分上下兩組:

**上組**(gap-2,置中):
1. Logo「V」(`text-2xl font-mono font-bold text-primary`,點擊回首頁)
2. 遊戲庫 `/library`(mdi--bookshelf)
3. 記錄 `/record`(mdi--report-box-multiple)
4. 掃描器 `/scanner`(mdi--folder-search)
5. 轉檔器 `/transformer`(mdi--file-replace)
6. 插件 `/plugin`(mdi--puzzle)
7. 資料庫檢視 `/database-inspector`(mdi--database-eye)

**下組**:
- ➕ 新增遊戲(DropdownMenu 向右展開:新增掃描器 / 單個遊戲 / 批量加入 / 從 Steam 匯入)
- 工具箱 ToolboxPopover(可設定隱藏)
- ⚙️ 設定 `/config`

規格:按鈕 `size-9`(36px),icon 20px;每個按鈕包 Tooltip(side="right");
目前路由用 `Nav` 元件的 active 樣式標示;右側 `border-r border-border`。

---

## 4. Titlebar(50px,自繪視窗標題列)

`components/Titlebar.tsx`。frameless window,整條是拖曳區(`draggable-area`),
互動元素標 `non-draggable`。由左至右:

1. **返回 / 前進**(32×32 icon 鈕,router.history)
2. **路由限定內容**:
   - `/library/*` → `LibraryTitlebarContent`:
     搜尋框(250px 寬、32px 高、`bg-background/50` 無邊框、可一鍵清除)
     + 首頁鈕 + 收藏集鈕 + 篩選鈕(有篩選時右上角浮 14px 清除小鈕)+ 排序鈕
   - 其他路由無此段
3. **彈性空白**(`flex-grow`)
4. **右側功能區**(32×32 icon 鈕):
   - 計時/監控狀態膠囊:8px 圓點 + 文字(執行中=綠、待機=藍、暫停=琥珀;tooltip 列出各遊戲計時狀態)
   - 日誌按鈕(開 LogDialog)
   - 過濾器群(僅 library):本地遊戲過濾 / 自訂可見性 / NSFW 過濾。
     三者全開時收攏成一顆「眼睛」鈕 + Popover,底部以 L/C/N 小字標示啟用項;
     NSFW 鈕左鍵切換過濾模式(ALL/SFW/NSFW 角標)、右鍵切換模糊等級
   - 亮/暗主題切換鈕
   - 雲端同步狀態鈕(同步中/成功/失敗/停用四種 icon,Popover 顯示詳情)
5. **視窗控制**(永遠固定顯示,不隨寬度隱藏):最小化 / 最大化-還原 / 關閉,
   30px 高、無圓角、hover 變色(關閉=destructive 紅)。

> 設計要點:標題列內容隨路由切換;寬度不足時中間內容 overflow 隱藏,視窗控制鈕永不消失。

---

## 5. Library 頁(核心三欄結構)

`pages/Library/main.tsx`:

```
┌─────────┬──────────────┬──────────────────────────────┐
│ Sidebar │  Librarybar  │  Outlet                      │
│  56px   │  預設 270px  │  flex-1                      │
│         │  0–400px     │  (Showcase / Game / 收藏集)  │
│         │  可拖曳調寬  │                              │
└─────────┴──────────────┴──────────────────────────────┘
```

- 中間隔一條 **1px 拖曳把手**:hover 加寬成 4px 並變 primary 色,雙擊重置 270px,
  可拖到 0(完全收合列表)。寬度持久化於 zustand(partialize)。

### 5.1 Librarybar(遊戲列表欄)

`components/Librarybar/`:

- 內容依狀態切換(`GameList/main.tsx`):
  篩選中 → FilterGame;搜尋中 → Search;
  分組=收藏集 → Collection(**Accordion** 折疊分組);
  分組=遊玩狀態 → PlayStatusGames;其他欄位 → Others。
- 每列 `GameNav`:18px 圓角小圖示 + 遊戲名(truncate,过长時 marquee)+
  右側排序值/狀態小圖示(10px,如遊玩狀態打勾、NSFW 警告)。
  支援拖放排序(pragmatic-drag-and-drop)、右鍵 ContextMenu。
- 底部浮動 `PositionButton`:一鍵捲動定位到目前選中的遊戲。
- 載入中:置中 spinner(32px 邊框旋轉)+ 提示字。

### 5.2 Showcase(遊戲庫首頁)

`components/Showcase/main.tsx`,垂直三段,包在 ScrollArea:

1. **RecentGames 最近遊玩**(橫向捲動列):
   - 標題列:文字 + 虛線分隔線(SeparatorDashed)+ 左右捲動箭頭(每次捲 872px,throttle 750ms)。
   - 第 1 個遊戲用 **BigGamePoster**(333×222,3:2 橫幅),其餘用標準海報;最多 15 個。
   - 容器寬 `calc(100vw - libraryBarWidth - 60px)`,隨左欄寬度連動。
2. **Collections 收藏集**(橫向卡片列,CollectionPoster)。
3. **AllGames 全部遊戲**(虛擬化海報牆):
   - `@tanstack/react-virtual` row virtualizer。
   - 規格常數(`posterGridMetrics.ts`):
     | 參數 | 值 |
     |---|---|
     | 海報寬 | 148px |
     | 海報高 | 222px(2:3) |
     | 標題區高 | 24px |
     | 最小行內間距 | 24px |
     | 行距 | 40px |
   - 欄數依容器寬自動計算。
- 右下角浮動 `ScrollToTopButton`。
- 空庫狀態:置中 60px 手把 icon + 歡迎標語 + 「新增掃描器」按鈕。
- 批量模式:Ctrl+A 全選、Esc 取消;選取時頂部浮 FloatingButtons(批量編輯)。

**GamePoster 互動**(148×222,`rounded-lg`):
- hover:外圈 `ring-2 ring-primary`;可設定顯示懸停播放鈕(PlayButton)。
- 左上角選取框:hover 或選中時出現,選中為 primary 底色打勾。
- 海報下方單行粗體遊戲名(truncate)。
- NSFW 遊戲依設定 blur 圖片;標題模糊模式下用 base64 假字遮名,hover 才顯示真名。
- 右鍵 ContextMenu(啟動、編輯、刪除等操作)。

### 5.3 Game 遊戲詳情頁

`components/Game/main.tsx`。整頁直向捲動,背景由 Light 層提供遊戲背景圖(視差)。

```
┌────────────────────────────────────────────┐
│ (遊戲背景圖,隨捲動視差淡出)              │
│  Header                                    │
│  ┌───────────────────────────┬──────────┐  │
│  │ 遊戲名(text-2xl bold)    │ 封面圖   │  │
│  │ 原名(可選)              │ h=170px  │  │
│  │ [開始遊戲 170×40] [⚙管理]  │ 2:3      │  │
│  └───────────────────────────┴──────────┘  │
│  Record 摘要列(最後遊玩/總時長/評分…)     │
│ ──────────────────────────────────────────  │
│  Tabs(底線樣式,四等分寬)                 │
│  總覽 | 記錄 | 存檔 | 回憶                  │
│ ──────────────────────────────────────────  │
│  TabsContent                               │
└────────────────────────────────────────────┘
```

- Header 有兩種佈局可選:`standard`(上圖)與 `compact`(HeaderCompact,內距 p-4)。
- 遊戲名可點擊複製(toast);封面可點擊開 ImageViewer 大圖;右鍵可編輯媒體。
- **Overview tab**:`grid grid-cols-1 lg:grid-cols-4 gap-5`
  - 左 3 欄:Description(遊戲簡介,markdown)+ Tags(標籤卡片)
  - 右 1 欄:Information(資訊卡)+ ExtraInformation + RecommendedGames + RelatedSites
- Record tab:遊玩時間統計;Save tab:存檔管理;Memory tab:截圖/回憶(瀑布流)。
- Tab 選擇持久化(zustand),捲動位置事件廣播給 Light 做視差。
- 內容區 padding:`p-7 pt-4`;Header `px-7 py-5`。

---

## 6. Record 頁(遊玩統計)

`pages/Record/main.tsx`。與 Config 相同的頁面骨架:
`ScrollArea` + `pt-[34px] px-6 pb-6`,大標 `text-2xl font-bold` + 水平 Tabs。

- 6 個 tab:總覽 / 年度 / 月度 / 週報 / 評分 / 生成報告。
- Tab 狀態存 **router search param**(`?tab=`),支援 Ctrl+←/→ 切換;
  `date`/`year` 參數有嚴格的 ISO 驗證與「營業日邊界」換算。
- Overview 頂部:4 張 StatCard,`grid-cols-1 md:grid-cols-2 lg:grid-cols-4 gap-4`
  (Card 內 16px icon + `text-2xl font-bold` 數值)。
- 圖表:recharts AreaChart / BarChart / Brush,色票用 `var(--primary)`、`--chart-1~5`。

---

## 7. Config 頁(設定)

`pages/Config/main.tsx`。**不是左側選單,而是水平 Tabs**(同 Record 骨架):

- 11 個 tab:一般 / 外觀 / 進階 / 元資料 / 主題 / 快捷鍵 / 雲端同步 / 刮削器 / 資料庫 / 網路 / 關於。
- Tab 狀態存 zustand;支援 `pendingSection` 錨點(`#config-section-*`)從別處跳轉並捲動到指定小節。
- 每個子頁統一模式:`Card > CardHeader(CardTitle) > CardContent`,
  內部用宣告式 `ConfigItem`(hookType=config、controlType=switch/select/fileinput…)減少樣板。
- 小節標題:`border-b pb-2`。
- **Theme tab 是純 CSS 編輯器**:等寬字 Textarea(高 `calc(85vh - 280px)`)+
  預設主題 combobox(cmdk Command + Popover;default / mutsumi / moonlight)。

---

## 8. Dialog 型流程(掛在 RootLayout)

| 流程 | 形式 | 要點 |
|---|---|---|
| GameAdder 新增遊戲 | Dialog 三步 state machine | ①搜尋(`60vw × 80vh`,資料源選擇+搜尋結果列表)→ ②review(重複檢查)→ ③選背景(`50vw × 80vh`);本地遊戲跳過③;禁 ESC/外點關閉;送出後 toast.promise 背景下載 |
| GameBatchAdder | Dialog | 選資料夾掃描 → 勾選批量加入 |
| SteamImporter | Dialog | 第三方匯入 |
| GameScannerManager | 獨立頁 + 3 Dialog | 掃描器狀態卡含 Progress;編輯/全域設定/失敗資料夾 |
| GamePropertiesDialog | Dialog(多 tab) | 遊戲媒體/元資料編輯 |
| LogDialog / UpdateDialog | Dialog | 日誌檢視、自動更新 |
| GameSearch | Input + Select | 非 cmdk;刮削器搜尋走 IPC |

---

## 9. 主題系統 / Design Tokens

`styles/globals.css`(Tailwind v4):

- shadcn 標準 HSL CSS 變數,`:root` 亮色 / `.dark` 暗色(`@custom-variant dark`):
  `--background --foreground --card(-foreground) --popover(-foreground)
  --primary(-foreground) --secondary(-foreground) --muted(-foreground)
  --accent(-foreground) --destructive(-foreground) --border --input --ring
  --chart-1~5 --radius --font-current --font-sans --font-mono`
- 預設主色:亮色 `hsl(223 42% 57%)`,暗色 `hsl(223 45% 44%)`(藍)。
- **自訂主題 = 注入整段 CSS**:`ThemeProvider` 把使用者 CSS 寫進
  `<style id="custom-theme">` 覆蓋變數(不靠程式算色;culori 只用於 color-picker 元件)。
- 圓角:`--radius: 0.625rem`(10px);sm = −4px、md = −2px、lg = 原值、xl = +4px。
- 字體:預設 `--font-current: 'LXGW WenKai Mono'`(霞鶩文楷等寬,內建 @font-face,可自訂)。
- 玻璃變數(由 Light 動態寫入 root):`--glass-opacity`、`--glass-blur`。
- 預設暗色;dark / light / follow-system 存 localStorage 並經 IPC 同步主進程。
- 自訂 breakpoint:`3xl`(用於大間距變體)。

### 關鍵尺寸速查

| 項目 | 值 |
|---|---|
| Sidebar 寬 | 56px(按鈕 36px、icon 20px) |
| Titlebar 高 | 50px(按鈕 32×32,視窗控制高 30px) |
| Librarybar 寬 | 預設 270px,範圍 0–400px,把手 1px |
| 搜尋框 | 250 × 32px |
| 標準海報 | 148 × 222px(2:3)+ 24px 標題區 |
| 大海報(最近遊玩首位) | 333 × 222px(3:2) |
| 海報牆間距 | 行內 ≥24px,行距 40px |
| 詳情頁封面 | 高 170px |
| 開始遊戲鈕 | 170 × 40px |
| 頁面內容 padding | 設定/記錄頁 `34px 24px 24px`;詳情頁 `28px` |
| 卡片間距 | gap-5(20px)為主 |
| 圓角基準 | 10px |

---

## 10. 交互模式總結(值得借鑑)

1. **透明面板 + 全局玻璃背景**:所有容器 `bg-transparent`,背景圖/模糊/透明度集中一處管理,
   換主題、換背景只需動 Light 層;詳情頁背景隨路由自動切換並視差淡出。
2. **三欄可調式遊戲庫**:icon 主導航(56px)→ 可拖曳列表欄(0–400px)→ 內容區;
   列表欄可完全收合,拖曳把手 hover 高亮、雙擊重置。
3. **標題列即工具列**:搜尋/篩選/排序放標題列而非內容區,內容區保持乾淨;
   工具列內容隨路由切換;空間不足時多按鈕收攏成 Popover。
4. **右鍵無處不在**:海報、列表項、詳情頁背景都有 ContextMenu;
   部分按鈕左鍵/右鍵各有功能(NSFW 過濾/模糊)。
5. **狀態持久化**:列表欄寬、詳情頁 tab、分組方式、捲動位置全部持久化(zustand persist / router search param)。
6. **海量列表一律虛擬化**:海報牆與遊戲列表皆然,常數集中在單一模組。
7. **NSFW 分級**:過濾模式(全部/隱藏/只看)× 模糊等級(關/圖/圖+名)正交組合,
   標題模糊用假字 + hover 顯示。
8. **重流程用 Dialog、管理用獨立頁**:新增遊戲是精靈式 Dialog;掃描器管理是頁面;
   全域 Dialog 掛 RootLayout,任何頁面都能觸發。
9. **錯誤邊界到路由級**:每個路由有 errorComponent,單頁錯誤可恢復。
10. **回饋機制統一**:非同步操作一律 `toast.promise`(loading/success/error);
    計時、雲端同步等背景狀態在標題列以小圓點/圖示常駐。

---

## 11. 對 Wolfshelf 的建議

- Wolfshelf 目前為 Rust 專案;若採 Tauri/Electron + Web frontend,上述佈局可直接沿用:
  `56px icon rail + 50px 自繪 titlebar + 可調列表欄 + 內容區` 是此類遊戲庫管理器的成熟骨架。
- 優先實作順序建議:App Shell(含背景層)→ Library 三欄 → 海報牆(虛擬化)→
  詳情頁(Header + Tabs)→ 設定頁(Card + ConfigItem 模式)→ Dialog 流程。
- Design tokens 先定:HSL 語義色變數 + `--radius` + 玻璃層變數,主題即可用「注入 CSS」低成本支援。
- 若用 Rust 原生 GUI(egui/iced),仍可複製相同的分欄比例與尺寸常數,但玻璃擬態與 CSS 主題機制需另尋替代。
