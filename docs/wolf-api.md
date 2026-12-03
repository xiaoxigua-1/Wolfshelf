# Wolf API 文件

> 整理自 Wolf server 的 OpenAPI 3.1 schema(`Wolf API v0.1`),
> 並已對**執行中的 server 實測驗證**(rootless Podman,UNIX socket)。
> 原始 schema 可隨時從執行中的 server 取得:`GET /api/v1/openapi-schema`
> 官方文件:<https://games-on-whales.github.io/wolf/stable/>

---

## 1. 總覽

- **Base URL**(開發環境):`http://localhost/`(schema 定義);實際部署時 HTTP 預設埠 **47989**、HTTPS **47984**
- **本機測試環境實際接口**(rootless Podman,已驗證可用):

  ```bash
  curl --unix-socket /run/user/1000/wolf/wolf.sock http://localhost/api/v1/openapi-schema
  # 其他端點同理,例如:
  curl --unix-socket /run/user/1000/wolf/wolf.sock http://localhost/api/v1/apps
  ```

  (系統級部署則常見 `/var/run/wolf/wolf.sock`;URL 中的 host 只是佔位,實際走 socket)
- 所有 API 路徑前綴:`/api/v1`
- **寫入操作一律用 POST**(含刪除),讀取用 GET;沒有 PUT/PATCH/DELETE
- 三種回應形態:
  1. 一般 JSON(見 §2)
  2. **SSE**:`GET /events` 事件訂閱
  3. **NDJSON streaming**:`POST /docker/images/pull` 保持連線,每行一個 JSON 進度事件

### 慣例與陷阱

- 很多欄位是 **required 但可為 null**(schema 用 `anyOf [T, null]`),客戶端序列化時**不能省略欄位**,要明確送 `null`。
- `pin` 型別是 **`int[]`(數字陣列)或 null**,不是字串;但 `POST /pair/client` 的 `pin` 例外,是**字串**。
- Runner 是 **tagged union**,以 `type` 欄區分 `"process"` / `"docker"`(見 §5.1)。
- 回應的 `success` 欄位永遠存在;錯誤時 HTTP 500(部分 400/404)+ `error` 訊息。

---

## 2. 通用回應格式

```jsonc
// GenericSuccessResponse
{ "success": true }

// GenericErrorResponse
{ "success": false, "error": "message" }
```

列表型回應 = `success` + 對應陣列欄位(`apps` / `profiles` / `clients` / `sessions` / `lobbies` / `requests`)。

---

## 3. 端點總表

### Apps(Moonlight 應用程式)

| Method | Path | 說明 | Request | Response |
|---|---|---|---|---|
| GET | `/apps` | 列出所有會在 Moonlight client 顯示的 app | — | `AppListResponse` |
| POST | `/apps/add` | 新增 app | `App`(完整物件) | Generic success |
| POST | `/apps/delete` | 刪除 app | `{ id }` | Generic success |

### Profiles(使用者設定檔)

| Method | Path | 說明 | Request | Response |
|---|---|---|---|---|
| GET | `/profiles` | 列出所有 profile | — | `ProfileListResponse` |
| POST | `/profiles/add` | 建立 profile | `Profile`(完整物件) | Generic success |
| POST | `/profiles/remove` | 移除 profile | `{ id }` | Generic success |

### Clients & Pairing(客戶端與配對)

| Method | Path | 說明 | Request | Response |
|---|---|---|---|---|
| GET | `/clients` | 列出已配對客戶端 | — | `PairedClientsResponse` |
| GET | `/pair/pending` | 列出等待配對中的 Moonlight client | — | `PendingPairRequestsResponse` |
| POST | `/pair/client` | 完成配對 | `{ pair_secret, pin }`(pin 為字串) | Generic success |
| POST | `/unpair/client` | 解除配對 | `{ client_id }` | Generic success |
| POST | `/clients/settings` | 更新客戶端設定 | `UpdateClientSettingsRequest` | Generic success(400/404/500) |

### Sessions(串流 session)

| Method | Path | 說明 | Request | Response |
|---|---|---|---|---|
| GET | `/sessions` | 列出進行中的串流 session | — | `StreamSessionListResponse` |
| POST | `/sessions/add` | 建立 session | `StreamSession`(完整物件) | `{ success, session_id }` |
| POST | `/sessions/start` | 啟動 session | `{ session_id, video_session, audio_session }` | Generic success |
| POST | `/sessions/pause` | 暫停 session | `{ session_id }` | Generic success |
| POST | `/sessions/stop` | 停止 session | `{ session_id }` | Generic success |
| POST | `/sessions/input` | 送輸入封包 | `{ session_id, input_packet_hex }` | Generic success |

### Lobbies(多人遊戲大廳)

| Method | Path | 說明 | Request | Response |
|---|---|---|---|---|
| GET | `/lobbies` | 列出所有 lobby | — | `LobbiesResponse` |
| POST | `/lobbies/create` | 建立 lobby | `CreateLobbyRequest` | `{ success, lobby_id }` |
| POST | `/lobbies/join` | 加入 lobby | `{ lobby_id, moonlight_session_id, pin? }` | Generic success |
| POST | `/lobbies/leave` | 離開 lobby | `{ lobby_id, moonlight_session_id }` | Generic success |
| POST | `/lobbies/stop` | 停止 lobby | `{ lobby_id, pin? }` | Generic success |

### Runners / Docker / 工具

| Method | Path | 說明 | Request | Response |
|---|---|---|---|---|
| POST | `/runners/start` | 在指定 session 中啟動 runner | `{ session_id, runner, stop_stream_when_over }` | Generic success |
| POST | `/docker/images/pull` | 拉取 image(**NDJSON 進度串流**) | `{ image_name }` | 逐行 JSON 進度,最後 `{ success }` |
| GET | `/docker/images/inspect?image_name=…` | inspect image(原樣轉發 Docker API JSON) | query param | Docker inspect JSON |
| GET | `/utils/get-icon?icon_path=…` | 取得 app icon PNG | query param | 圖片 |
| GET | `/events` | **SSE** 事件訂閱 | — | event stream |
| GET | `/openapi-schema` | 取得本 OpenAPI schema | — | JSON |

---

## 4. 核心資料模型

### 4.1 Runner(tagged union)

```jsonc
// type = "process":直接跑指令
{ "type": "process", "run_cmd": "firefox" }

// type = "docker":跑容器(Wolf 會按需建立/銷毀)
{
  "type": "docker",
  "name": "Steam",
  "image": "ghcr.io/games-on-whales/steam:edge",
  "mounts": ["/host/path:/container/path:rw"],
  "env": ["KEY=VALUE"],
  "devices": ["/dev/dri"],
  "ports": ["8080:8080/tcp"],
  "base_create_json": null   // 可選:直接覆寫 Docker create JSON(字串)
}
```

### 4.2 App

| 欄位 | 型別 | 說明 |
|---|---|---|
| `id` | string | 唯一 ID |
| `title` | string | Moonlight 中顯示的名稱 |
| `icon_png_path` | string \| null | icon 位置;**實測可為本地路徑或 HTTPS URL**(內建 app 用 GitHub 上的 PNG),本地路徑才搭配 `/utils/get-icon` |
| `support_hdr` | bool | HDR 支援 |
| `h264_gst_pipeline` / `hevc_gst_pipeline` / `av1_gst_pipeline` | string | 各編碼的 GStreamer pipeline |
| `opus_gst_pipeline` | string | 音訊 pipeline |
| `render_node` | string | GPU render node(如 `/dev/dri/renderD128`) |
| `start_virtual_compositor` | bool | 是否啟動虛擬 Wayland compositor |
| `start_audio_server` | bool | 是否啟動音訊 server |
| `runner` | Runner | 見 §4.1 |

> 實測注意:GStreamer pipeline 字串內含模板佔位符(`{session_id}`、`{width}`、`{height}`、
> `{slices_per_frame}`、`{bitrate}` 等),由 Wolf 在建立 session 時代入,客戶端不需要自行展開。

### 4.3 Profile

| 欄位 | 型別 |
|---|---|
| `id` / `name` / `icon_png_path` | string |
| `pin` | int[] \| null(有此值則切換 profile 需 PIN) |
| `apps` | App[](每個 profile 有自己的 app 清單) |

### 4.4 PairedClient / 配對

```jsonc
// GET /clients → clients[]
{
  "client_id": "…",            // 由客戶端憑證衍生
  "app_state_folder": "…",     // 該客戶端的 app 狀態目錄
  "settings": ClientSettings   // 見 §4.6
}

// GET /pair/pending → requests[]
{ "pair_secret": "…", "client_ip": "192.168.x.x" }

// POST /pair/client
{ "pair_secret": "…", "pin": "1234" }   // pin 是 Moonlight 端產生的字串
```

### 4.5 StreamSession

| 欄位 | 型別 | 說明 |
|---|---|---|
| `client_ip` | string | 客戶端 IP |
| `aes_key` / `aes_iv` | string | 串流加密金鑰 |
| `rtsp_fake_ip` | string | RTSP 用 IP |
| `video_width` / `video_height` / `video_refresh_rate` | int | 視訊模式 |
| `audio_channel_count` | int | 聲道數 |
| `app_id` / `client_id` | string \| null | 關聯 app / client |
| `client_settings` | ClientSettings \| null | 覆寫設定 |

> 注意:`GET /sessions` 回傳的 session 物件**不含 `session_id`**(schema 如此);
> `session_id` 由 `POST /sessions/add` 回應取得,後續操作都要帶它。

### 4.6 ClientSettings / PartialClientSettings

| 欄位 | 型別 | 說明 |
|---|---|---|
| `run_uid` / `run_gid` | int | runner 執行的 uid/gid |
| `controllers_override` | (`XBOX`\|`PS`\|`NINTENDO`\|`AUTO`)[] | 手把類型覆寫 |
| `mouse_acceleration` | number | 滑鼠加速度 |
| `v_scroll_acceleration` / `h_scroll_acceleration` | number | 滾輪加速度 |
| `motion_controller_override` | `XBOX`\|`PS`\|`NINTENDO`\|`AUTO` | 體感控制器覆寫(**live server 新增欄位**,舊版 schema 沒有) |

- `PartialClientSettings`:同欄位但全部可 null,**只更新有給值的欄位**。
- 實測 `GET /clients` 預設值:`run_uid=1000, run_gid=1000, controllers_override=[],` 各加速度 `1.0`,`motion_controller_override="AUTO"`。
- `UpdateClientSettingsRequest`:`{ client_id, app_state_folder: string|null, settings: Partial|null }`
  ——`app_state_folder` 與 `settings` 是 **required 但可 null**。

### 4.7 Lobby

```jsonc
// GET /lobbies → lobbies[]
{
  "id": "…",
  "name": "…",
  "icon_png_path": null,
  "multi_user": true,
  "started_by_profile_id": "…",
  "pin_required": false,
  "stop_when_everyone_leaves": true,
  "runner": { /* Runner */ },
  "connected_sessions": ["session_id", …]
}
```

`CreateLobbyRequest`(皆 required):

| 欄位 | 型別 | 說明 |
|---|---|---|
| `profile_id` | string | 建立者 profile |
| `name` | string | 大廳名稱 |
| `icon_png_path` | string \| null | |
| `multi_user` | bool | 是否多人 |
| `pin` | int[] \| null | null = 公開大廳 |
| `stop_when_everyone_leaves` | bool | 全员離開自動停止 |
| `video_settings` | VideoSettings | 見 §4.8 |
| `audio_settings` | `{ channel_count: int }` | |
| `client_settings` | Partial \| null | |
| `runner_state_folder` | string | 狀態目錄 |
| `runner` | Runner | |

### 4.8 進階串流參數(sessions/start 用)

`VideoSession`(皆 required):`display_mode`(`{width, height, refreshRate}`)、
`gst_pipeline`、`render_node`、`session_id`、`port`、`timeout_ms`、`wait_for_ping`、
`packet_size`、`frames_with_invalid_ref_threshold`、`fec_percentage`、
`min_required_fec_packets`、`bitrate_kbps`、`slices_per_frame`、
`color_range`(`JPEG`|`MPEG`)、`color_space`(`BT601`|`BT709`|`BT2020`)、
`client_ip`、`rtp_secret_payload`(byte[16])。

`AudioSession`(皆 required):`gst_pipeline`、`session_id`、`encrypt_audio`、
`aes_key`、`aes_iv`、`port`、`wait_for_ping`、`client_ip`、
`rtp_secret_payload`(byte[16])、`packet_duration`、`audio_mode`。

`AudioMode`:`channels`、`streams`、`coupled_streams`、
`speakers`(`FRONT_LEFT`/`FRONT_RIGHT`/`FRONT_CENTER`/`LOW_FREQUENCY`/`BACK_LEFT`/`BACK_RIGHT`/`SIDE_LEFT`/`SIDE_RIGHT`/`MAX_SPEAKERS`)、
`bitrate`、`sample_rate`。

`VideoSettings`(建立 lobby 用,較簡化):`width`、`height`、`refresh_rate`、
`wayland_render_node`、`runner_render_node`、`video_producer_buffer_caps`。

---

## 5. 典型流程

### 5.1 配對新客戶端

```
Moonlight client 發起配對(顯示 PIN)
  → GET  /pair/pending          取得 { pair_secret, client_ip }
  → POST /pair/client           { pair_secret, pin: "客戶端顯示的PIN" }
  → GET  /clients               確認配對成功
```

### 5.2 手動建立串流 session

```
POST /sessions/add     完整 StreamSession 物件 → 回傳 session_id
POST /sessions/start   { session_id, video_session, audio_session }
POST /runners/start    { session_id, runner, stop_stream_when_over }
POST /sessions/input   { session_id, input_packet_hex }   # 持續送輸入
POST /sessions/pause | /sessions/stop
```

> 一般由 Moonlight 協定自動觸發;此組 API 供自製 client / 測試使用。
> 輸入封包格式見官方 protocols/input-data 文件。

### 5.3 多人 Lobby

```
POST /lobbies/create   → lobby_id
POST /lobbies/join     { lobby_id, moonlight_session_id, pin? }
GET  /lobbies          查看 connected_sessions
POST /lobbies/leave    個別離開
POST /lobbies/stop     整個停止(pin_required 時需帶 pin)
```

### 5.4 管理 App(搭配 image 拉取)

```
POST /docker/images/pull     { image_name }        # 讀 NDJSON 進度直到完成
GET  /docker/images/inspect?image_name=…           # 確認 image 存在
POST /apps/add               完整 App 物件(runner.type="docker", image=…)
GET  /apps                                       # Moonlight 端即可看到
```

### 5.5 事件監聽

`GET /events`(SSE)可用於 UI 即時更新:session 建立/停止、配對請求、lobby 變化等,
避免輪詢列表端點。

---

## 6. 實作備註(Wolfshelf client 開發)

1. **API 無認證層**(schema 未定義 security scheme)——綁在 localhost/UNIX socket,
   對外暴露時需自行加 reverse proxy 認證。
2. Rust client 建議用 serde 的 `#[serde(tag = "type")]` enum 對應 Runner union;
   nullable-required 欄位用 `Option<T>` 但**不加** `skip_serializing_if`(要送 out null)。
3. `pin` 的 int[] 與字串兩種形態容易踩雷,型別要分開定義。
4. `/docker/images/pull` 不是標準 request/response,要用串流讀取(逐行 parse)。
5. schema 中 `rtp_secret_payload` 的 `minItems/maxItems` 值是字串 `"16"`(上游產生器的小瑕疵),
   實作以 16 bytes 為準。
6. 本文件基於 API v0.1;Wolf 升級後可用 `GET /openapi-schema` 重新比對差異。
