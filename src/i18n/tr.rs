//! Turkish translation strings.

pub fn lookup(key: &str) -> Option<&'static str> {
    Some(match key {
        // Panels
        "panel.music" => "Müzik",
        "panel.search" => "Arama",
        "panel.ai" => "Yapay Zeka",
        "panel.calendar" => "Takvim",
        "panel.todo" => "Yapılacaklar",
        "panel.notes" => "Notlar",
        "panel.widgets" => "Araçlar",
        "panel.wallpapers" => "Duvar Kağıdı",
        "panel.tools" => "Dönüştürücü",
        "panel.shelf" => "Dosya Rafı",
        "panel.taskmgr" => "Görev Yöneticisi",
        "panel.screentime" => "Ekran Süresi",
        "panel.clipboard" => "Pano",
        "panel.notifications" => "Bildirimler",
        "panel.controls" => "Hızlı Kontroller",
        "panel.settings" => "Ayarlar",

        // Music
        "music.nothing" => "Şu an çalan yok",
        "music.hint" => "Spotify, Firefox veya herhangi bir MPRIS oynatıcı başlatın",
        "music.lyrics_off" => "Eşzamanlı şarkı sözü kapalı (Ayarlar'dan açabilirsiniz)",
        "music.lyrics_wait" => "Şarkı sözleri aranıyor…",
        "music.lyrics_none" => "Şarkı sözü bulunamadı",

        // Search
        "search.placeholder" => "Uygulama ara, hesapla (örn. 24*7) veya web'de ara…",
        "search.launcher_placeholder" => "Uygulamalarda ara…",
        "search.recent" => "Son Açılanlar",
        "search.apps" => "Uygulamalar",
        "search.all_apps" => "Tüm Uygulamalar",
        "search.files" => "Dosyalar",
        "search.calc" => "Sonuç",
        "search.web" => "Web'de ara:",
        "search.empty" => "Eşleşen sonuç yok",

        // AI
        "ai.subtitle" => "Yapay zeka asistanlarına tek tıkla ulaş",

        // Calendar
        "cal.placeholder" => "örn. yarın 14:30 toplantı, 10 dk sonra çay",
        "cal.understood" => "Planlandı:",
        "cal.empty" => "Bu günde hatırlatıcı veya etkinlik yok",
        "cal.reminders" => "Hatırlatıcılar",
        "cal.events" => "Takvim Etkinlikleri",

        // Todo
        "todo.placeholder" => "Görev ekle (örn. cuma kira öde)…",
        "todo.done_group" => "tamamlandı",
        "todo.empty" => "Her şey tamam! Yukarıdan yeni görev ekleyebilirsiniz.",
        "todo.overdue" => "Gecikti",

        // Notes
        "notes.placeholder" => "Hızlı notlar alın — otomatik kaydedilir…",
        "notes.clear" => "Temizle",
        "notes.copy" => "Kopyala",
        "notes.chars" => "karakter",

        // Widgets
        "widgets.weather" => "Hava Durumu",
        "widgets.drives" => "Diskler",
        "widgets.timer" => "Sayaç",
        "widgets.wind" => "Rüzgar",
        "widgets.free" => "boş",
        "widgets.start" => "Başlat",
        "widgets.pause" => "Duraklat",
        "widgets.reset" => "Sıfırla",

        // Wallpapers
        "wall.calm" => "Sakin",
        "wall.nature" => "Doğa",
        "wall.space" => "Uzay",
        "wall.minimal" => "Minimal",
        "wall.daily" => "Günlük",
        "wall.apply" => "Uygula",
        "wall.loading" => "Duvar kağıtları yükleniyor…",

        // Tools
        "tools.screenshot" => "Ekran Görüntüsü",
        "tools.area" => "Alan Seç",
        "tools.window" => "Pencere",
        "tools.fullscreen" => "Tam Ekran",
        "tools.convert" => "Yerel Dönüştürücü",
        "tools.pick_file" => "Dönüştürmek için dosya bırakın veya seçin",
        "tools.pick_btn" => "Dosya seç",
        "tools.converted" => "Orijinal dosyanın yanına kaydedildi",

        // File Shelf
        "shelf.copy" => "Kopyala",
        "shelf.move" => "Taşı",
        "shelf.add" => "+ Ekle",
        "shelf.empty" => "Dosyaları adaya bırakın veya + Ekle'ye tıklayın",
        "shelf.clear" => "Temizle",

        // Task Manager
        "taskmgr.cpu" => "İşlemci",
        "taskmgr.mem" => "Bellek",
        "taskmgr.end" => "Sonlandır",
        "taskmgr.sort_cpu" => "Sırala: CPU",
        "taskmgr.sort_mem" => "Sırala: RAM",

        // Screen time
        "screentime.today" => "Bugün",
        "screentime.week" => "Son 7 gün",
        "screentime.clear" => "Geçmişi temizle",
        "screentime.empty" => "Henüz uygulama kullanım verisi yok",

        // Clipboard
        "clip.placeholder" => "Pano geçmişinde ara…",
        "clip.empty" => "Pano geçmişi boş",
        "clip.pinned" => "Sabitlendi",
        "clip.clear" => "Sabitsizleri sil",

        // Notifications
        "notif.empty" => "Bildirim yok",
        "notif.clear_all" => "Tümünü temizle",

        // Quick Controls
        "ctrl.volume" => "Ses",
        "ctrl.brightness" => "Parlaklık",
        "ctrl.wifi" => "Wi-Fi",
        "ctrl.bluetooth" => "Bluetooth",
        "ctrl.airplane" => "Uçak Modu",
        "ctrl.nightlight" => "Gece Işığı",
        "ctrl.energy" => "Güç Tasarrufu",
        "ctrl.dnd" => "Rahatsız Etme",
        "ctrl.dock" => "Glass Dock",
        "ctrl.back" => "Geri",
        "ctrl.on" => "Açık",
        "ctrl.off" => "Kapalı",
        "ctrl.unavailable" => "Kullanılamıyor",
        "ctrl.scanning" => "Taranıyor…",
        "ctrl.empty" => "Öğe bulunamadı",

        // Popups
        "popup.volume" => "Ses",
        "popup.muted" => "Sessiz",
        "popup.brightness" => "Parlaklık",
        "popup.mic_on" => "Mikrofon Açık",
        "popup.mic_off" => "Mikrofon Kapalı",
        "popup.caps_on" => "Caps Lock Açık",
        "popup.caps_off" => "Caps Lock Kapalı",
        "popup.reminder" => "Hatırlatıcı",
        "popup.timer_done" => "Süre doldu!",

        // Settings
        "set.general" => "Genel",
        "set.appearance" => "Görünüm",
        "set.tabs" => "Sekmeler",
        "set.dock" => "Dock",
        "set.about" => "Hakkında",
        "set.language" => "Dil",
        "set.autostart" => "Açılışta başlat",
        "set.shape" => "Ada şekli",
        "set.shape_hanging" => "Üst çentik",
        "set.shape_floating" => "Yüzen hap",
        "set.theme" => "Tema",
        "set.opacity" => "Saydamlık",
        "set.idle" => "Kapalı görünüm",
        "set.dock_enable" => "Glass Dock",
        "set.dock_edge" => "Dock konumu",
        "set.dock_floating" => "Yüzen dock",
        "set.hide_sysbar" => "Mevcut alt/üst barı gizle",
        "set.dock_hide" => "Otomatik gizle",
        "set.dock_import" => "Mevcut panelden çek",
        "set.suppress_sys_notif" => "Sistem bildirim popuplarını kapat",
        "set.version" => "Sürüm",
        "set.developer" => "Geliştirici",
        "set.data_dir" => "Ayar ve veriler yerelde saklanır",
        "set.report_issue" => "Sorun Bildir",

        // Dock Context Menu
        "dock.ctx.open" => "Aç",
        "dock.ctx.new_window" => "Yeni Pencere",
        "dock.ctx.bring_front" => "Öne Getir",
        "dock.ctx.minimize" => "Simge Durumuna Küçült",
        "dock.ctx.pin" => "Dock'a Sabitle",
        "dock.ctx.unpin" => "Dock'tan Çıkar",
        "dock.ctx.move_left" => "Sola Taşı",
        "dock.ctx.move_right" => "Sağa Taşı",
        "dock.ctx.move_up" => "Yukarı Taşı",
        "dock.ctx.move_down" => "Aşağı Taşı",
        "dock.ctx.close" => "Pencereyi Kapat",
        "dock.ctx.add_app" => "Uygulama Ekle…",
        "dock.ctx.import_pins" => "Mevcut Panelden Çek",
        "dock.ctx.settings" => "Dock Ayarları",
        "dock.ctx.floating" => "Yüzen Mod",
        "dock.ctx.disable" => "Dock'u Kapat",
        _ => return None,
    })
}
