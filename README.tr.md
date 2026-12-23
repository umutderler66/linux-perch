<div align="center">

# linux-perch

**Linux (Wayland & X11) için saf Rust ile yazılmış hafif Dynamic Island ve opsiyonel Glass Dock. GTK/WebView yok.**

[![CI](https://github.com/umutderler66/linux-perch/actions/workflows/ci.yml/badge.svg)](https://github.com/umutderler66/linux-perch/actions/workflows/ci.yml)
[![Lisans: MIT](https://img.shields.io/badge/Lisans-MIT-blue.svg)](LICENSE)
![Saf Rust](https://img.shields.io/badge/Rust-Saf%20Rust-orange)
![Wayland & X11](https://img.shields.io/badge/Ekran-Wayland%20%7C%20X11-2be4ea)

[English](README.md) · [Türkçe](README.tr.md)

<br>

![Kapalı Dynamic Island](docs/screenshots/closed.png)

</div>

`linux-perch`, Linux masaüstünüzün üst kenarına zarif bir çentik (veya yüzen hap) olarak yerleşir; saati, tarihi veya çalan şarkıyı gösterir. Üzerine geldiğinizde veya tıkladığınızda 15 yerleşik sekmeye açılır: dalgalı çubuklu MPRIS2 müzik + şarkı sözü, uygulama/matematik araması, yapay zeka kısayolları, takvim ve doğal dil hatırlatıcıları, yapılacaklar, notlar, hava durumu/diskler/sayaç, duvar kağıtları, ekran görüntüsü ve yerel dosya dönüştürücü, dosya rafı, `/proc` görev yöneticisi, ekran süresi, pano geçmişi, bildirimler ve hızlı sistem kontrolleri — artı opsiyonel **Glass Dock**.

- **Saf Rust ve hafif.** GTK, Qt, Electron veya WebView olmadan tek ~8.4 MB çalıştırılabilir dosya (`tiny-skia` + `cosmic-text` + `smithay-client-toolkit` + `x11rb` + `zbus`).
- **Wayland + X11 çift destek.** Wayland'da doğrudan `zwlr_layer_shell_v1` kullanır; desteklemeyen ortamlarda şeffaf şekilde X11'e (EWMH + ARGB + XShape tıklama geçirgenliği) geçer.
- **Tamamen gizlilik odaklı.** Hesap yok, telemetri yok. Tüm veriler yerelde `~/.config/linux-perch/` ve `~/.local/share/linux-perch/` altında saklanır.
- **İki dilli (TR / EN).** Sistem dilini otomatik algılar; Türkçe doğal dil hatırlatıcılarını (`"yarın 14:30 toplantı"`, `"10 dk sonra çay"`, `"cuma 10:00 rapor"`) doğrudan anlar.

---

## Ekran Görüntüleri

| | |
|---|---|
| **Müzik (MPRIS2 + LRCLIB)** — albüm kapağı, dalgalı ilerleme çubuğu, ses ayarı ve eşzamanlı şarkı sözleri.<br>![Müzik](docs/screenshots/music.png) | **Hızlı Kontroller** — PipeWire/PulseAudio ses, parlaklık, pil, Wi-Fi, Bluetooth, Uçak Modu, Gece Işığı, Güç Tasarrufu, Rahatsız Etme.<br>![Kontroller](docs/screenshots/controls.png) |
| **Takvim ve Hatırlatıcılar** — Türkçe ve İngilizce doğal dil çözümleme (`"yarın 14:30 toplantı"`, `"10 dk sonra çay"`) + `.ics` takvim abonelikleri.<br>![Takvim](docs/screenshots/calendar.png) | **Arama ve Hesap Makinesi** — `.desktop` uygulamaları hızlı başlatma, yerleşik matematik motoru, dosya ve web araması.<br>![Arama](docs/screenshots/search.png) |
| **Araçlar (Widget'lar)** — Open-Meteo hava durumu, bağlı diskler ve kapalı adada canlı görünen geri sayım sayacı.<br>![Araçlar](docs/screenshots/widgets.png) | **Görev Yöneticisi (`/proc`)** — harici araç olmadan CPU ve RAM grafikleri, sıralanabilir süreç listesi, `SIGTERM` sonlandırma.<br>![Görev Yöneticisi](docs/screenshots/taskmgr.png) |
| **Pano Geçmişi** — `wl-paste`/`xclip`/`xsel` ile 200 öğeye kadar geçmiş, sabitleme, anlık filtreleme.<br>![Pano](docs/screenshots/clipboard.png) | **Bildirimler** — okunmamış sayaç rozeti ve tek tıkla temizleme; ada bildirimleri etkinken çift popup olmaması için yerel sistem bildirim popuplarını (GNOME, KDE, XFCE, Cinnamon, MATE, Dunst, SwayNC, Mako) otomatik kapatıp çıkışta geri yükler (**Ayarlar → Genel** veya `--keep-system-notifications`).<br>![Bildirimler](docs/screenshots/notifications.png) |
| **Dosya Rafı** — Wayland sürükle-bırak desteği, Kopyala/Taşı geçişi.<br>![Dosya Rafı](docs/screenshots/shelf.png) | **OSD Açılır Haplar** — ses, parlaklık, mikrofon, Caps Lock, pil ve hatırlatıcı bildirimleri.<br>![OSD Popup](docs/screenshots/popup.png) |

### Opsiyonel Glass Dock (Varsayılan Olarak Kapalı)

`linux-perch`, mevcut masaüstü barınıza dokunmamak için **Glass Dock kapalı** olarak kurulur ve başlar. İstediğiniz zaman doğrudan Dynamic Island içinden (**Ayarlar → Dock**) tek tıkla açıp kapatabilir, `config.toml` içinde `[dock] enabled = true` yapabilir veya `--dock` bayrağıyla başlatabilirsiniz.

Glass Dock açıldığında `linux-perch` **mevcut masaüstü alt/üst barlarını otomatik olarak gizler** (Ubuntu/GNOME Dock, Dash to Dock, Dash to Panel, kuruluysa Hide Top Bar eklentisi ve XFCE/Cinnamon/MATE/KDE panelleri); Dock'u kapattığınızda veya uygulamadan çıktığınızda **eski barları otomatik olarak geri yükler** (ikisini birlikte görmek isterseniz `--keep-system-bar` kullanabilirsiniz). İlk açılışta **mevcut masaüstü panelindeki sabitli uygulamaları otomatik olarak çeker** (veya istediğiniz zaman **Ayarlar → Dock → Mevcut panelden çek** ile senkronize edebilirsiniz). Dock'taki **Başlat** simgesinden Uygulama Başlatıcısını açarak `+` / `✓` butonlarıyla Dock'a uygulama ekleyip çıkarabilir, aktif pencere simgesine sol tıklayarak küçültüp büyütebilir veya herhangi bir simgeye / Dock arka planına **sağ tıklayarak** menüyü (Yeni Pencere, Küçült/Öne Getir, Sabitle/Çıkar, Sırala, Pencereyi Kapat, Dock Ayarları) kullanabilirsiniz.

![Glass Dock](docs/screenshots/dock.png)

---

## Masaüstü ve Compositor Uyumluluğu

| Ortam | Protokol | Durum | Not |
|---|---|---|---|
| **Hyprland, Sway, Niri, River, Wayfire** | Wayland (`wlr-layer-shell`) | Tam destek | Overlay/Top katmanı, tıklama geçirgen giriş bölgesi |
| **KDE Plasma 6 (Wayland)** | Wayland (`wlr-layer-shell`) | Tam destek | `zwlr_layer_shell_v1` desteği mevcut |
| **COSMIC** | Wayland (`wlr-layer-shell`) | Tam destek | Doğal layer-shell desteği |
| **i3, bspwm, XFCE, Cinnamon, MATE, KDE X11, Ubuntu X11** | X11 (`x11rb` + EWMH + XShape) | Tam destek | ARGB saydamlık, XRandR monitör algılama, tam ekran gizleme |
| **GNOME Wayland (Mutter)** | XWayland yedeği | Yedek mod | GNOME Mutter `zwlr_layer_shell_v1` desteklemediği için `--backend auto` otomatik XWayland/X11 kullanır |

---

## Kurulum

`./install.sh` gerekli sistem paketlerini (`build-essential`, `pkg-config`, `libxkbcommon-dev`, `libwayland-dev`, `xclip`, `scrot`), Rust (`rustup default stable`) kurulumunu ve PATH ayarlarını otomatik olarak yapar. Glass Dock **varsayılan olarak kapalı** kurulur; dilerseniz ada içindeki **Ayarlar → Dock** bölümünden istediğiniz an açıp kapatabilirsiniz (açıldığında mevcut sistem barını otomatik gizler, kapatıldığında geri yükler):

```bash
git clone https://github.com/umutderler66/linux-perch.git
cd linux-perch
./install.sh --run                    # kur ve Dynamic Island'ı başlat (Glass Dock varsayılan kapalı)
./install.sh --autostart --run        # açılışta otomatik başlatma + hemen çalıştırma
./install.sh --systemd                # systemd --user servisi olarak etkinleştirme
```

### Yararlı Komutlar ve Seçenekler

```bash
# GitHub'dan güncelleyip yeniden kurma ve hemen başlatma
cd ~/linux-perch && git pull && ./install.sh --run

# İsteğe bağlı: Glass Dock açık şekilde kurma ve başlatma (mevcut barı otomatik gizler)
./install.sh --dock --run

# İsteğe bağlı: Açılışta Glass Dock ile otomatik başlatma
./install.sh --dock --autostart --run

# Mevcut Ubuntu / masaüstü alt barını gizlemeden deneme
linux-perch --dock --keep-system-bar

# Gizlenmiş alt/üst barı elle geri açma
linux-perch --restore-system-bar

# Tamamen kaldırıp eski yerel barı geri yükleme
./install.sh --uninstall
```

### Manuel Derleme

```bash
sudo apt-get update && sudo apt-get install -y build-essential pkg-config libxkbcommon-dev libwayland-dev curl xclip scrot
cargo build --release
./target/release/linux-perch
```

---

## Komut Satırı Bayrakları

| Bayrak | Açıklama |
|---|---|
| `--backend auto\|wayland\|x11\|headless` | Görüntü arka ucunu seçer (`auto` önce Wayland, sonra X11 dener) |
| `--dock` / `--no-dock` | Bu oturum için Glass Dock'u açar veya kapatır |
| `--keep-system-bar` / `--hide-system-bar` | Glass Dock etkinken masaüstünün yerel alt barını korur veya zorla gizler |
| `--restore-system-bar` | Önceden gizlenmiş yerel alt barı geri yükleyip çıkar |
| `--keep-system-notifications` | Ada bildirimleri açıkken yerel sistem bildirim popuplarını da görünür bırakır |
| `--restore-system-notifications` | Önceden kapatılmış sistem bildirim popuplarını geri açıp çıkar |
| `--settings` | Doğrudan Ayarlar sekmesi açık şekilde başlatır |
| `--check-env` | Masaüstü ortamı, Wayland/X11, MPRIS, pil ve araç tanılama çıktısı verir |
| `--print-default-config` | Varsayılan `config.toml` içeriğini yazdırır |
| `--screenshots <DİZİN>` | 12 örnek ekran görüntüsünü headless olarak `<DİZİN>` içine üretir |
| `--install-autostart` / `--uninstall-autostart` | `~/.config/autostart/linux-perch.desktop` dosyasını yönetir (`--dock` ile birlikte kullanılabilir) |
| `--smoke-exit-ms <MS>` | Headless/Xvfb duman testleri için belirtilen ms sonunda temiz çıkış yapar |

---

## Hata Bildirimi ve Destek

Kurulum veya kullanım sırasında bir sorun yaşarsanız [GitHub Issues](https://github.com/umutderler66/linux-perch/issues/new/choose) sayfasından hata bildirimi açabilirsiniz.

Sorunun hızlıca çözülebilmesi için lütfen terminalde aşağıdaki tanılama komutunu çalıştırıp çıktısını (ve varsa `/tmp/linux-perch.log` içindeki hata satırlarını) bildiriminize ekleyin:

```bash
linux-perch --check-env
```

---

## Geliştirici, Teşekkür ve Lisans

- **Geliştirici:** [umutderler66](https://github.com/umutderler66)
- **İlham:** [Rover1218/PixelPerch](https://github.com/Rover1218/PixelPerch) (MIT) projesinden esinlenilerek Linux için sıfırdan saf Rust ile geliştirilmiştir.
- **Lisans:** MIT — ayrıntılar için [LICENSE](LICENSE) ve [NOTICE.md](NOTICE.md) dosyalarına bakabilirsiniz.
