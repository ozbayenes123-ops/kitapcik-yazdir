#![cfg_attr(windows, windows_subsystem = "windows")]
//! Kitapçık Yazdır — pencereli arayüz (egui). Adobe uygulamaları tarzında
//! koyu çalışma alanı: üst bar • sol simge rayı • ortada gri tuval üzerinde
//! beyaz sayfa • sağda özellik paneli • altta durum çubuğu.
//!
//! PDF dizilim motoru `kitapcik_yazdir` kütüphanesindedir; arayüz yalnızca
//! onu kullanır. Yeni girdi yüklenince tüm görüntü önbellekleri (GPU
//! dokuları dahil) temizlenir ve çıktı adı yeni kitaptan türetilir;
//! ayarlar değişince çıktı "güncel değil" işaretlenir ve Yazdır'a
//! basılırsa önce baskı PDF'i yeniden üretilir.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use egui::{Color32, Context, CornerRadius, FontId, Frame, Margin, Pos2, Rect, RichText, Stroke, TextureHandle, Ui};
use kitapcik_yazdir::{baski, dizilim, kilavuz, sayfa, yazici};

// ------------------------------ model ---------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sekme {
    Kitapcik,
    Kaynak,
    Kilavuz,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kip {
    Kitapcik,
    Ikiup,
    Duz,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cift {
    Kisa,
    Uzun,
    Yok,
}

/// Önizlemedeki bir A4 yüzü. `sol`/`sag` kaynak sayfa numaraları (1-tabanlı).
#[derive(Clone, Debug)]
struct Yuz {
    fasikul: usize,
    tabaka: usize,
    on: bool,
    sol: Option<u32>,
    sag: Option<u32>,
}

struct App {
    // Dosyalar
    girdi: String,
    yuklu: String,
    girdi_kimlik: String,
    cikti: String,
    cikti_guncel: bool,
    toplam: Option<u32>,
    sayfalar: String,
    secili: HashSet<u32>,
    // Dizilim
    kip: Kip,
    grup: usize,
    kenar: f32,
    orta: f32,
    kat: bool,
    // Yazıcı
    yazicilar: Vec<String>,
    varsayilan: Option<String>,
    yazici_idx: usize,
    kopya: u32,
    cift: Cift,
    renkli: bool,
    arka_uc: String,
    kurulum: Arc<Mutex<Option<String>>>,
    kuruluyor: bool,
    // Arayüz durumu
    sekme: Sekme,
    koyu: bool,
    plan: String,
    plan_acik: bool,
    log: Vec<String>,
    // Kitapçık önizlemesi
    yuzler: Vec<Yuz>,
    yuz_idx: usize,
    olcek: f32,
    gercek_icerik: bool,
    yuz_tex: HashMap<u32, TextureHandle>,
    yuz_sira: VecDeque<u32>,
    // Kaynak PDF galerisi
    kaynak_tex: HashMap<u32, TextureHandle>,
    kaynak_sira: VecDeque<u32>,
    kaynak_bas: usize,
    kaynak_sutun: usize,
    kaynak_satir: usize,
    kaynak_hata: bool,
}

/// Ekranda tutulan kaynak sayfa dokusunun üst sınırı (bellek için).
const MAX_KAYNAK_DOKU: usize = 48;

impl Default for App {
    fn default() -> Self {
        let yazicilar = yazici::yazici_adlari();
        let varsayilan = yazici::varsayilan_yazici();
        let manuel = yazicilar.iter().position(|a| a == "Manual_Duplex");
        let yazici_idx = manuel.map(|i| i + 1).unwrap_or(0);
        let cift = if manuel.is_some() {
            Cift::Uzun
        } else {
            Cift::Kisa
        };
        Self {
            girdi: String::new(),
            yuklu: String::new(),
            girdi_kimlik: String::new(),
            cikti: String::new(),
            cikti_guncel: false,
            toplam: None,
            sayfalar: "hepsi".into(),
            secili: HashSet::new(),
            kip: Kip::Kitapcik,
            grup: 0,
            kenar: 4.0,
            orta: 6.0,
            kat: true,
            yazicilar,
            varsayilan,
            yazici_idx,
            kopya: 1,
            cift,
            renkli: true,
            arka_uc: yazici::arka_uc_adi().into(),
            kurulum: Arc::new(Mutex::new(None)),
            kuruluyor: false,
            sekme: Sekme::Kitapcik,
            koyu: tema_yukle(),
            plan: String::new(),
            plan_acik: false,
            log: vec!["PDF seçin; sayfalar ve kitapçık yüzleri burada görünecek.".into()],
            yuzler: Vec::new(),
            yuz_idx: 0,
            olcek: 1.0,
            gercek_icerik: true,
            yuz_tex: HashMap::new(),
            yuz_sira: VecDeque::new(),
            kaynak_tex: HashMap::new(),
            kaynak_sira: VecDeque::new(),
            kaynak_bas: 1,
            kaynak_sutun: 4,
            kaynak_satir: 2,
            kaynak_hata: false,
        }
    }
}

// ------------------------------ davranış ------------------------------------

impl App {
    fn p(&self) -> Palet {
        palet(self.koyu)
    }

    fn gunluk(&mut self, s: impl Into<String>) {
        self.log.push(s.into());
        if self.log.len() > 200 {
            self.log.remove(0);
        }
    }

    fn secili_yazici(&self) -> Option<&str> {
        if self.yazici_idx == 0 {
            None
        } else {
            self.yazicilar.get(self.yazici_idx - 1).map(String::as_str)
        }
    }

    fn duplex_adi(&self) -> &'static str {
        match self.cift {
            Cift::Kisa => "kisa",
            Cift::Uzun => "uzun",
            Cift::Yok => "yok",
        }
    }

    fn secim_listesi(&self) -> Option<Vec<u32>> {
        let t = self.toplam?;
        if t == 0 {
            return None;
        }
        sayfa::secimi_coz(&self.sayfalar, t).ok()
    }

    fn secimi_oku(&mut self) {
        if let Ok(v) = self.secim_listesi().ok_or(()) {
            self.secili = v.into_iter().collect();
        }
    }

    /// Thumbnail tıklaması: sayfayı seçime ekle/çıkar, aralık metnini yenile.
    fn sayfa_cevir(&mut self, n: u32) {
        if self.secili.contains(&n) {
            self.secili.remove(&n);
        } else {
            self.secili.insert(n);
        }
        let mut v: Vec<u32> = self.secili.iter().copied().collect();
        v.sort_unstable();
        let t = self.toplam.unwrap_or(0);
        self.sayfalar = if v.len() as u32 == t {
            "hepsi".into()
        } else {
            v.iter().map(u32::to_string).collect::<Vec<_>>().join(",")
        };
        self.yenile();
    }

    /// İki görüntü önbelleğini de GPU dokularıyla birlikte boşaltır.
    /// Yeni kitap yüklenirken eski kitabın sayfalarının görünmemesi için şarttır.
    fn onbellek_temizle(&mut self, ctx: &Context) {
        for (_, t) in self.yuz_tex.drain() {
            ctx.tex_manager().write().free(t.id());
        }
        self.yuz_sira.clear();
        for (_, t) in self.kaynak_tex.drain() {
            ctx.tex_manager().write().free(t.id());
        }
        self.kaynak_sira.clear();
    }

    fn girdi_yukle(&mut self, ctx: &Context, yol: PathBuf) {
        self.onbellek_temizle(ctx);
        self.secili.clear();
        self.yuz_idx = 0;
        self.plan_acik = false;
        self.kaynak_bas = 1;
        self.kaynak_hata = false;
        self.cikti_guncel = false;
        self.girdi = yol.to_string_lossy().into_owned();
        self.girdi_kimlik = girdi_kimlik(&yol);
        match lopdf::Document::load(&yol) {
            Ok(doc) => {
                let n = doc.get_pages().len() as u32;
                self.toplam = Some(n);
                self.yuklu = self.girdi.clone();
                self.sayfalar = "hepsi".into();
                // Çıktı adı her zaman yeni girdiden türetilir; eski kitabın
                // çıktı yolu yeni kitapta yanlışlıkla kullanılmaz.
                let mut c = yol.clone();
                c.set_file_name(format!(
                    "{}-kitapcik.pdf",
                    c.file_stem().unwrap_or_default().to_string_lossy()
                ));
                self.cikti = c.to_string_lossy().into_owned();
                self.yenile();
                self.gunluk(format!("Girdi: {} ({} sayfa)", yol.display(), n));
            }
            Err(e) => {
                self.toplam = None;
                self.yenile();
                self.gunluk(format!("Girdi açılamadı: {e:#}"));
            }
        }
    }

    /// Elle yazılan girdi yolu: dosya varsa yükle, yoksa metni son yüklenene döndür.
    fn elle_girdi(&mut self, ctx: &Context) {
        let t = self.girdi.trim().to_owned();
        if t == self.yuklu {
            return;
        }
        let yol = PathBuf::from(&t);
        if yol.is_file() {
            self.girdi_yukle(ctx, yol);
        } else {
            self.gunluk(format!("Dosya bulunamadı: {t}"));
            self.girdi = self.yuklu.clone();
        }
    }

    /// Seçim/dizilim değiştiğinde plan ve önizleme yüzlerini yeniden kurar.
    /// Her yenilemede çıktı "güncel değil" işaretlenir.
    fn yenile(&mut self) {
        self.cikti_guncel = false;
        self.secimi_oku();
        self.plan.clear();
        self.yuzler.clear();
        self.yuz_idx = 0;
        let Some(sayfalar) = self.secim_listesi() else {
            return;
        };
        if self.grup != 0 && self.grup % 4 != 0 {
            self.plan = "Fasikül 4'ün katı olmalı (16, 20, 28, 32) ya da 0.".into();
            return;
        }
        match self.kip {
            Kip::Kitapcik => {
                self.plan = dizilim::plan_metni(&sayfalar, self.grup);
                for (fi, fas) in dizilim::gruplara_bol(&sayfalar, self.grup)
                    .iter()
                    .enumerate()
                {
                    for (yi, (sol, sag)) in dizilim::kitapcik_yuzleri(fas).iter().enumerate() {
                        self.yuzler.push(Yuz {
                            fasikul: fi + 1,
                            tabaka: yi / 2 + 1,
                            on: yi % 2 == 0,
                            sol: *sol,
                            sag: *sag,
                        });
                    }
                }
            }
            Kip::Ikiup => {
                self.plan = format!(
                    "Ardışık 2-up: {} sayfa yan yana, {} A4 yüz.",
                    sayfalar.len(),
                    sayfalar.len().div_ceil(2)
                );
            }
            Kip::Duz => self.plan = format!("Düz baskı: {} sayfa sırayla.", sayfalar.len()),
        }
    }

    fn plan_html_yaz(&mut self) {
        let Some(sayfalar) = self.secim_listesi() else {
            return;
        };
        if self.kip == Kip::Kitapcik && (self.grup == 0 || self.grup % 4 == 0) {
            let dizin = Path::new("onizleme");
            match kitapcik_yazdir::onizleme::html_onizleme_yaz(&sayfalar, self.grup, dizin) {
                Ok(idx) => self.gunluk(format!("HTML önizleme kopyası: {}", idx.display())),
                Err(e) => self.gunluk(format!("HTML önizleme yazılamadı: {e:#}")),
            }
        }
    }

    fn pdf_uret(&mut self) -> bool {
        if self.girdi.is_empty() || self.cikti.is_empty() {
            self.gunluk("Girdi ve çıktı yolu gerekli.");
            return false;
        }
        let Some(sayfalar) = self.secim_listesi() else {
            self.gunluk("Sayfa seçimi geçersiz.");
            return false;
        };
        let girdi = PathBuf::from(&self.girdi);
        let cikti = PathBuf::from(&self.cikti);
        let ayar = baski::BaskiAyar {
            kenar_boslugu_mm: self.kenar as f64,
            orta_pay_mm: self.orta as f64,
            kat_cizgisi: self.kat,
        };
        let sonuc = match self.kip {
            Kip::Kitapcik => baski::kitapcik_pdf_uret(&girdi, &cikti, &sayfalar, self.grup, &ayar)
                .map(|r| {
                    format!(
                        "{} fasikül, {} A4 yüz ({} yaprak)",
                        r.fasikul, r.yuz, r.yaprak
                    )
                }),
            Kip::Ikiup => baski::ikiup_pdf_uret(&girdi, &cikti, &sayfalar, &ayar)
                .map(|r| format!("{} A4 yüz", r.yuz)),
            Kip::Duz => duz_kopyala(&girdi, &cikti, &sayfalar).map(|_| "düz sıralı".into()),
        };
        match sonuc {
            Ok(ozet) => {
                self.cikti_guncel = true;
                self.gunluk(format!("Üretildi: {} ({ozet})", cikti.display()));
                true
            }
            Err(e) => {
                self.gunluk(format!("Üretim hatası: {e:#}"));
                false
            }
        }
    }

    fn yazdir(&mut self) {
        if self.girdi.is_empty() {
            self.gunluk("Önce PDF seçin.");
            return;
        }
        // Çıktı güncel değilse (yeni kitap / ayar değişti) önce üret; eski
        // kitabın PDF'ini yanlışlıkla basmak bu akışta mümkün değildir.
        if !self.cikti_guncel || !Path::new(&self.cikti).exists() {
            self.gunluk("Baskı PDF'i güncel değil; yeniden üretiliyor…");
            if !self.pdf_uret() {
                self.gunluk("PDF üretilemediği için yazdırma iptal edildi.");
                return;
            }
        }
        if self.yazicilar.is_empty() && self.varsayilan.is_none() {
            self.gunluk(yazici::yazici_yardim_metni());
            return;
        }
        let sec = yazici::Yazdirma {
            yazici: self.secili_yazici(),
            kopya: self.kopya,
            duplex: self.duplex_adi(),
            renkli: self.renkli,
        };
        match yazici::pdf_yazdir_bilgi(Path::new(&self.cikti), &sec) {
            Ok(bilgi) => {
                for satir in bilgi.lines() {
                    self.gunluk(satir.to_string());
                }
            }
            Err(e) => self.gunluk(format!("Yazdırma hatası: {e:#}")),
        }
    }

    fn ciktiyi_ac(&self) {
        if self.cikti.is_empty() {
            return;
        }
        #[cfg(windows)]
        let _ = yazici::gizli(std::process::Command::new("cmd"))
            .args(["/C", "start", "", &self.cikti])
            .spawn();
        #[cfg(not(windows))]
        let _ = std::process::Command::new("xdg-open")
            .arg(&self.cikti)
            .spawn();
    }

    fn yazicilari_yenile(&mut self) {
        self.yazicilar = yazici::yazici_adlari();
        self.varsayilan = yazici::varsayilan_yazici();
        if let Some(i) = self.yazicilar.iter().position(|a| a == "Manual_Duplex") {
            self.yazici_idx = i + 1;
            self.cift = Cift::Uzun;
        }
        self.arka_uc = yazici::arka_uc_adi().into();
        self.gunluk(format!(
            "{} yazıcı bulundu{}.",
            self.yazicilar.len(),
            self.varsayilan
                .as_ref()
                .map(|a| format!("; varsayılan: {a}"))
                .unwrap_or_default()
        ));
    }

    fn altyapi_kur(&mut self) {
        if self.kuruluyor {
            return;
        }
        self.kuruluyor = true;
        self.gunluk("Yazdırma altyapısı hazırlanıyor…");
        let paylas = Arc::clone(&self.kurulum);
        std::thread::spawn(move || {
            let mesaj = match yazici::altyapi_kur() {
                Ok(()) => "Kurulum tamam; Yazdır'a basabilirsiniz.".to_string(),
                Err(e) => format!("{e:#}"),
            };
            *paylas.lock().unwrap() = Some(mesaj);
        });
    }

    fn kurulum_kontrol(&mut self) {
        if !self.kuruluyor {
            return;
        }
        let mesaj = self.kurulum.lock().unwrap().take();
        if let Some(mesaj) = mesaj {
            self.gunluk(mesaj);
            self.kuruluyor = false;
        }
    }

    /// Seçili yüzdeki iki kaynak sayfanın gerçek görüntüsünü yükler.
    /// Çıktı PDF'i üretilmiş olmasını beklemez; PDF seçilir seçmez çalışır.
    fn sayfa_goruntuleri(&mut self, ctx: &Context) {
        if !self.gercek_icerik || self.girdi.is_empty() {
            return;
        }
        let Some(yuz) = self.yuzler.get(self.yuz_idx).cloned() else {
            return;
        };
        for no in [yuz.sol, yuz.sag].into_iter().flatten() {
            if self.yuz_tex.contains_key(&no) {
                continue;
            }
            if let Some(tex) = render_tek(
                ctx,
                &self.girdi,
                &self.girdi_kimlik,
                no as usize,
                60,
                "kitapcik-sayfa",
            ) {
                if let Some(eski) = self.yuz_tex.insert(no, tex) {
                    ctx.tex_manager().write().free(eski.id());
                }
                self.yuz_sira.retain(|x| *x != no);
                self.yuz_sira.push_back(no);
                while self.yuz_sira.len() > 8 {
                    if let Some(eski_no) = self.yuz_sira.pop_front() {
                        if let Some(t) = self.yuz_tex.remove(&eski_no) {
                            ctx.tex_manager().write().free(t.id());
                        }
                    }
                }
            }
        }
    }

    fn kaynak_adet(&self) -> usize {
        self.kaynak_sutun.max(2) * self.kaynak_satir.max(1)
    }

    /// Kaynak PDF sayfalarını küçük resim olarak yükler (yalnız görünür aralık,
    /// düşük çözünürlük, LRU önbellek — bellek kullanımı sınırlı).
    fn kaynak_goruntuler(&mut self, ctx: &Context) {
        let Some(toplam) = self.toplam else { return };
        if self.kaynak_hata {
            return;
        }
        let adet = self.kaynak_adet();
        let ilk = self.kaynak_bas.min(toplam as usize);
        let son = (ilk + adet - 1).min(toplam as usize);
        let eksik: Vec<u32> = (ilk..=son)
            .map(|n| n as u32)
            .filter(|n| !self.kaynak_tex.contains_key(n))
            .collect();
        if eksik.is_empty() {
            return;
        }
        match render_coklu(ctx, &self.girdi, &self.girdi_kimlik, &eksik, 24, "kitapcik-kaynak") {
            Ok(yeni) => {
                for (n, tex) in yeni {
                    if let Some(eski) = self.kaynak_tex.insert(n, tex) {
                        ctx.tex_manager().write().free(eski.id());
                    }
                    self.kaynak_sira.retain(|x| *x != n);
                    self.kaynak_sira.push_back(n);
                    while self.kaynak_sira.len() > MAX_KAYNAK_DOKU {
                        if let Some(eski_no) = self.kaynak_sira.pop_front() {
                            if let Some(t) = self.kaynak_tex.remove(&eski_no) {
                                ctx.tex_manager().write().free(t.id());
                            }
                        }
                    }
                }
            }
            Err(e) => {
                self.kaynak_hata = true;
                self.gunluk(format!("Kaynak küçük resimleri üretilemedi: {e}"));
            }
        }
    }

    fn pdf_sec(&mut self, ctx: &Context) {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter("PDF", &["pdf"])
            .pick_file()
        {
            self.girdi_yukle(ctx, p);
        }
    }

    // ------------------------------ arayüz -----------------------------------

    fn ust_bar(&mut self, ctx: &Context) {
        let p = self.p();
        egui::TopBottomPanel::top("ust")
            .exact_height(54.0)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.ust)
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal_centered(|ui| {
                            logo_ciz(ui, 32.0);
                            ui.add_space(4.0);
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new("Kitapçık Yazdır")
                                        .size(16.0)
                                        .strong()
                                        .color(p.metin),
                                );
                                let alt = if self.girdi.is_empty() {
                                    "PDF seçilmedi".to_string()
                                } else {
                                    let ad = Path::new(&self.girdi)
                                        .file_name()
                                        .map(|s| s.to_string_lossy().into_owned())
                                        .unwrap_or_default();
                                    format!("{ad} • {} sayfa", self.toplam.unwrap_or(0))
                                };
                                ui.add(egui::Label::new(RichText::new(alt).size(11.5).color(p.soluk)).truncate());
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let yazdir_etiket = if !self.girdi.is_empty() && !self.cikti_guncel {
                                    "Yazdır (PDF üretilecek)"
                                } else {
                                    "Yazdır"
                                };
                                if dugme(ui, Some(Ikon::Yazdir), yazdir_etiket, Dugme::Birincil, true, "Baskı PDF'ini üretip yazıcıya gönderir") {
                                    self.yazdir();
                                }
                                if dugme(ui, Some(Ikon::Kaydet), "PDF Üret", Dugme::Ikincil, true, "Baskı PDF'ini üretir (yazdırmaz)") {
                                    self.pdf_uret();
                                }
                                if ikon_dugme(ui, if self.koyu { Ikon::Gunes } else { Ikon::Ay }, !self.koyu, if self.koyu { "Açık temaya geç" } else { "Koyu temaya geç" }) {
                                    self.koyu = !self.koyu;
                                    tema_kaydet(self.koyu);
                                    tema_uygula(ctx, self.koyu);
                                }
                            });
                        });
                    });
            });
    }

    /// Sol simge rayı (Adobe araç çubuğu gibi): Kitapçık / Kaynak / Kılavuz.
    fn sol_ray(&mut self, ctx: &Context) {
        let p = self.p();
        egui::SidePanel::left("ray")
            .exact_width(60.0)
            .resizable(false)
            .show(ctx, |ui| {
                let alan = ui.available_rect_before_wrap();
                ui.painter()
                    .rect_filled(alan, CornerRadius::same(0), p.ray);
                ui.vertical(|ui| {
                    ui.add_space(8.0);
                    for (s, ikon, ad) in [
                        (Sekme::Kitapcik, Ikon::Kitap, "Kitapçık"),
                        (Sekme::Kaynak, Ikon::Izgara, "Kaynak"),
                        (Sekme::Kilavuz, Ikon::Kilavuz, "Kılavuz"),
                    ] {
                        if ray_dugmesi(ui, ikon, ad, self.sekme == s, &p) {
                            self.sekme = s;
                        }
                    }
                });
            });
    }

    fn sag_panel(&mut self, ctx: &Context) {
        let p = self.p();
        egui::SidePanel::right("sag")
            .exact_width(324.0)
            .resizable(false)
            .show(ctx, |ui| {
                let kaydir_h = (ui.available_height() - 68.0).max(120.0);
                egui::ScrollArea::vertical()
                    .max_height(kaydir_h)
                    .auto_shrink([false, true])
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        bolum(ui, Ikon::Klasor, "Belge", &p, self, |ui, app| {
                            let ad = if app.girdi.is_empty() {
                                "PDF seçilmedi".to_string()
                            } else {
                                Path::new(&app.girdi)
                                    .file_name()
                                    .map(|s| s.to_string_lossy().into_owned())
                                    .unwrap_or_default()
                            };
                            ui.label(RichText::new(ad).size(14.0).strong().color(p.metin));
                            if !app.girdi.is_empty() {
                                ui.label(
                                    RichText::new(app.girdi.clone())
                                        .size(10.5)
                                        .color(p.soluk),
                                );
                            }
                            ui.add_space(4.0);
                            if dugme(ui, Some(Ikon::Klasor), "PDF Seç…", Dugme::Ikincil, true, "Kitap PDF'i seçer") {
                                app.pdf_sec(ctx);
                            }
                            ui.add_space(4.0);
                            let resp = ui.add(
                                egui::TextEdit::singleline(&mut app.girdi)
                                    .hint_text("girdi.pdf yolu")
                                    .desired_width(f32::INFINITY),
                            );
                            if resp.lost_focus() {
                                app.elle_girdi(ctx);
                            }
                            ui.label(RichText::new("Çıktı:").size(12.0).color(p.soluk));
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut app.cikti)
                                        .hint_text("kitapçık.pdf")
                                        .desired_width(f32::INFINITY),
                                )
                                .changed()
                            {
                                app.cikti_guncel = false;
                            }
                            ui.horizontal(|ui| {
                                if dugme(ui, Some(Ikon::Kaydet), "Farklı kaydet…", Dugme::Hayalet, true, "") {
                                    if let Some(p2) = rfd::FileDialog::new()
                                        .add_filter("PDF", &["pdf"])
                                        .set_file_name("kitapcik.pdf")
                                        .save_file()
                                    {
                                        app.cikti = p2.to_string_lossy().into_owned();
                                        app.cikti_guncel = false;
                                    }
                                }
                                if dugme(ui, Some(Ikon::DisariAc), "Aç", Dugme::Hayalet, !app.cikti.is_empty(), "Çıktı PDF'ini açar") {
                                    app.ciktiyi_ac();
                                }
                            });
                            ui.add_space(2.0);
                            durum_satiri(ui, app, &p);
                        });

                        bolum(ui, Ikon::Izgara, "Sayfalar", &p, self, |ui, app| {
                            let secili_idx = if app.sayfalar == "hepsi" {
                                Some(0)
                            } else if app.sayfalar == "hepsi:tek" {
                                Some(1)
                            } else if app.sayfalar == "hepsi:cift" {
                                Some(2)
                            } else {
                                None
                            };
                            if let Some(i) = segmentli(
                                ui,
                                &[("Tümü", None), ("Tekler", None), ("Çiftler", None)],
                                secili_idx,
                                &p,
                            ) {
                                app.sayfalar = match i {
                                    0 => "hepsi".into(),
                                    1 => "hepsi:tek".into(),
                                    _ => "hepsi:cift".into(),
                                };
                                app.yenile();
                            }
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut app.sayfalar)
                                        .hint_text("hepsi")
                                        .desired_width(f32::INFINITY),
                                )
                                .changed()
                            {
                                app.yenile();
                            }
                            ui.label(
                                RichText::new(format!(
                                    "{} sayfa seçili / {} toplam",
                                    app.secili.len(),
                                    app.toplam.unwrap_or(0)
                                ))
                                .size(12.5)
                                .strong()
                                .color(p.metin),
                            );
                            ui.label(
                                RichText::new("Örnek: 1-40,45 • Kaynak sekmesinden tıklayarak da seçin.")
                                    .size(11.0)
                                    .color(p.soluk),
                            );
                        });

                        bolum(ui, Ikon::Kitap, "Düzen", &p, self, |ui, app| {
                            let idx = match app.kip {
                                Kip::Kitapcik => 0,
                                Kip::Ikiup => 1,
                                Kip::Duz => 2,
                            };
                            if let Some(i) = segmentli(
                                ui,
                                &[("Kitapçık", None), ("2-up", None), ("Düz", None)],
                                Some(idx),
                                &p,
                            ) {
                                app.kip = match i {
                                    0 => Kip::Kitapcik,
                                    1 => Kip::Ikiup,
                                    _ => Kip::Duz,
                                };
                                app.yenile();
                            }
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Fasikül:").size(13.0).color(p.metin));
                                ui.add_enabled_ui(app.kip == Kip::Kitapcik, |ui| {
                                    if ui
                                        .add(egui::DragValue::new(&mut app.grup).speed(4).range(0..=200))
                                        .changed()
                                    {
                                        app.yenile();
                                    }
                                });
                                ui.label(RichText::new("0 = tek parça").size(11.5).color(p.soluk));
                            });
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Dış kenar").size(13.0).color(p.metin));
                                if ui
                                    .add(egui::Slider::new(&mut app.kenar, 0.0..=15.0).suffix(" mm"))
                                    .changed()
                                {
                                    app.cikti_guncel = false;
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Orta pay").size(13.0).color(p.metin));
                                if ui
                                    .add(egui::Slider::new(&mut app.orta, -10.0..=20.0).suffix(" mm"))
                                    .changed()
                                {
                                    app.cikti_guncel = false;
                                }
                            });
                            if ui.checkbox(&mut app.kat, "Kat çizgisi çiz").changed() {
                                app.cikti_guncel = false;
                            }
                        });

                        bolum(ui, Ikon::Yazdir, "Yazdırma", &p, self, |ui, app| {
                            ui.label(RichText::new(app.arka_uc.clone()).size(11.5).color(p.soluk));
                            if app.arka_uc.starts_with("YOK") && !app.kuruluyor {
                                if dugme(ui, Some(Ikon::Indir), "Altyapıyı kur", Dugme::Ikincil, true, "") {
                                    app.altyapi_kur();
                                }
                            }
                            if app.kuruluyor {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(RichText::new("Kuruluyor…").size(12.0).color(p.soluk));
                                });
                            }
                            ui.label(RichText::new("Yazıcı").size(12.0).color(p.soluk));
                            ui.horizontal(|ui| {
                                let genis = (ui.available_width() - 36.0).max(90.0);
                                let sec = app.yazici_idx;
                                let etiket = if sec == 0 {
                                    app.varsayilan.clone().unwrap_or_else(|| "Varsayılan".into())
                                } else {
                                    app.yazicilar.get(sec - 1).cloned().unwrap_or_default()
                                };
                                egui::ComboBox::from_id_salt("yazici")
                                    .selected_text(etiket)
                                    .width(genis)
                                    .show_ui(ui, |ui| {
                                        if let Some(ad) = &app.varsayilan.clone() {
                                            ui.selectable_value(&mut app.yazici_idx, 0, format!("Varsayılan ({ad})"));
                                        }
                                        for (i, ad) in app.yazicilar.iter().enumerate() {
                                            ui.selectable_value(&mut app.yazici_idx, i + 1, ad);
                                        }
                                    });
                                if ikon_dugme(ui, Ikon::Yenile, false, "Yazıcıları yenile") {
                                    app.yazicilari_yenile();
                                }
                            });
                            ui.add_space(2.0);
                            ui.label(RichText::new("Çift taraflı").size(12.0).color(p.soluk));
                            let cift_idx = match app.cift {
                                Cift::Kisa => 0,
                                Cift::Uzun => 1,
                                Cift::Yok => 2,
                            };
                            if let Some(i) = segmentli(
                                ui,
                                &[("Kısa kenar", None), ("Uzun kenar", None), ("Tek yüz", None)],
                                Some(cift_idx),
                                &p,
                            ) {
                                app.cift = match i {
                                    0 => Cift::Kisa,
                                    1 => Cift::Uzun,
                                    _ => Cift::Yok,
                                };
                            }
                            ui.label(RichText::new("Renk").size(12.0).color(p.soluk));
                            let renk_idx = if app.renkli { 0 } else { 1 };
                            if let Some(i) = segmentli(
                                ui,
                                &[("Renkli", None), ("Siyah-beyaz", Some(Ikon::Yari))],
                                Some(renk_idx),
                                &p,
                            ) {
                                app.renkli = i == 0;
                            }
                            if !app.renkli {
                                ui.label(
                                    RichText::new("Gri PDF üretilir; renk mürekkebi kullanılmaz (Manual_Duplex'ten bile).")
                                        .size(11.0)
                                        .color(p.soluk),
                                );
                            }
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Kopya").size(13.0).color(p.metin));
                                if dugme(ui, None, "−", Dugme::Ikincil, app.kopya > 1, "") {
                                    app.kopya = app.kopya.saturating_sub(1).max(1);
                                }
                                ui.add(egui::DragValue::new(&mut app.kopya).range(1..=999));
                                if dugme(ui, None, "+", Dugme::Ikincil, app.kopya < 999, "") {
                                    app.kopya = (app.kopya + 1).min(999);
                                }
                            });
                            if app.secili_yazici() == Some("Manual_Duplex") {
                                ui.add_space(4.0);
                                Frame::new()
                                    .fill(p.kart)
                                    .stroke(Stroke::new(1.0_f32, p.uyari))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::same(9))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ikon_boyut(ui, Ikon::Uyari, 16.0, p.uyari);
                                            // Dikey alt-ui içinde etiket kalan genişliğe sarılır;
                                            // yatay satırda sınırsız genişlik verip taşıyordu.
                                            ui.vertical(|ui| {
                                                ui.label(
                                                    RichText::new("Manuel çift taraflı: önler basılır, arkalar bekletilir. Çevirince `manual-duplex release` çalıştırın.")
                                                        .size(11.5)
                                                        .color(p.metin),
                                                );
                                            });
                                        });
                                    });
                            }
                        });

                        ui.add_space(6.0);
                        ui.collapsing(RichText::new("Günlük").color(self.p().soluk), |ui| {
                            egui::ScrollArea::vertical()
                                .max_height(150.0)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    for satir in &self.log {
                                        ui.label(RichText::new(satir).size(11.0).monospace().color(self.p().soluk));
                                    }
                                });
                        });
                    });
                // Sabit alt bilgi: kaydırma alanının dışında, her pencere boyutunda görünür.
                // Standart Button kullanılır; özel düğmenin genişlik hesabı
                // Frame içinde paneli taşıp metni sağa kaydırıyordu.
                ui.separator();
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    let yazdir_etiket = if !self.girdi.is_empty() && !self.cikti_guncel {
                        "Yazdır — önce PDF üretilecek"
                    } else {
                        "Yazdır"
                    };
                    let resp = ui.add(
                        egui::Button::new(
                            RichText::new(yazdir_etiket)
                                .size(15.0)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(p.vurgu)
                        .min_size(egui::vec2((ui.available_width() - 10.0).max(120.0), 38.0)),
                    );
                    if resp.clicked() {
                        self.yazdir();
                    }
                });
                ui.add_space(4.0);
            });
    }

    fn alt_bar(&self, ctx: &Context) {
        let p = self.p();
        egui::TopBottomPanel::bottom("alt")
            .exact_height(30.0)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.ust)
                    .inner_margin(Margin::symmetric(10, 4))
                    .show(ui, |ui| {
                        ui.horizontal_centered(|ui| {
                            let (renk, _ipucu) = durum_bilgisi(self);
                            nokta(ui, renk);
                            let son = self.log.last().map(String::as_str).unwrap_or("");
                            ui.add(egui::Label::new(RichText::new(son).size(11.5).color(p.metin)).truncate());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let mut sag = "A4 • Yatay • %100".to_string();
                                if !self.renkli {
                                    sag.push_str(" • Siyah-beyaz");
                                }
                                ui.label(RichText::new(sag).size(11.0).color(p.soluk));
                            });
                        });
                    });
            });
    }

    /// Tuval zemini boyar (Adobe gri çalışma alanı).
    fn sahne_temeli(&self, ui: &mut Ui) {
        let alan = ui.available_rect_before_wrap();
        ui.painter()
            .rect_filled(alan, CornerRadius::same(0), self.p().canvas);
    }

    fn kitapcik_sahnesi(&mut self, ctx: &Context, ui: &mut Ui) {
        self.sahne_temeli(ui);
        self.sayfa_goruntuleri(ctx);
        let p = self.p();
        if self.yuzler.is_empty() {
            self.bos_sahne(ui, ctx, &p);
            return;
        }
        let n = self.yuzler.len();
        self.yuz_idx = self.yuz_idx.min(n - 1);
        let yuz = self.yuzler[self.yuz_idx].clone();
        // Üst bilgi satırı
        ui.horizontal(|ui| {
            let on_arka = if yuz.on { "ÖN" } else { "ARKA" };
            ui.label(
                RichText::new(format!(
                    "Yüz {} / {}  •  Fasikül {} • {}. tabaka • {}",
                    self.yuz_idx + 1, n, yuz.fasikul, yuz.tabaka, on_arka
                ))
                .size(13.0)
                .strong()
                .color(p.canvas_metin),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if dugme(ui, Some(Ikon::Yenile), "Planı yenile", Dugme::Hayalet, true, "HTML önizleme kopyasını yazar") {
                    self.plan_html_yaz();
                }
                if dugme(ui, None, if self.plan_acik { "Planı gizle" } else { "Planı göster" }, Dugme::Hayalet, true, "") {
                    self.plan_acik = !self.plan_acik;
                }
                ui.checkbox(&mut self.gercek_icerik, RichText::new("Sayfa içerikleri").color(p.canvas_metin));
            });
        });
        // Sayfa (beyaz A4 yatay): ortalanmış, alt bilgi alanına sığacak boyutta
        let ayrilan = if self.plan_acik { 210.0 } else { 64.0 };
        let max_h = (ui.available_height() - ayrilan).max(150.0);
        let sinir_w = max_h * 841.89 / 595.28;
        let taban_w = (ui.available_width() - 48.0).min(sinir_w);
        let sayfa_w = (taban_w * self.olcek).min(sinir_w).max(120.0);
        let sayfa_h = sayfa_w * 595.28 / 841.89;
        ui.horizontal(|ui| {
            // Yatay ortalama yerine elle ortala: horizontal_centered satır
            // yüksekliğini kalan alanın tamamı yapıp alt denetimleri dışarı itiyordu.
            ui.add_space(((ui.available_width() - sayfa_w) / 2.0).max(0.0));
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(sayfa_w, sayfa_h),
                egui::Sense::hover(),
            );
            let boyaci = ui.painter_at(rect.expand(2.0));
            // Gölge
            let golge = Rect::from_min_size(
                rect.min + egui::vec2(5.0, 7.0),
                rect.size(),
            );
            boyaci.rect_filled(golge, CornerRadius::same(2), Color32::from_black_alpha(110));
            boyaci.rect_filled(rect, CornerRadius::same(2), Color32::WHITE);
            let kutular = [
                (
                    yuz.sol,
                    Rect::from_min_max(
                        rect.min + egui::vec2(rect.width() * 0.025, rect.height() * 0.07),
                        rect.min + egui::vec2(rect.width() * 0.487, rect.height() * 0.93),
                    ),
                ),
                (
                    yuz.sag,
                    Rect::from_min_max(
                        rect.min + egui::vec2(rect.width() * 0.513, rect.height() * 0.07),
                        rect.min + egui::vec2(rect.width() * 0.975, rect.height() * 0.93),
                    ),
                ),
            ];
            for (o, r) in kutular {
                boyaci.rect(
                    r,
                    CornerRadius::same(1),
                    Color32::TRANSPARENT,
                    Stroke::new(1.0_f32, Color32::from_rgb(150, 155, 165)),
                    egui::StrokeKind::Middle,
                );
                if let Some(no) = o {
                    let tex = if self.gercek_icerik {
                        self.yuz_tex.get(&no)
                    } else {
                        None
                    };
                    if let Some(tex) = tex {
                        let boyut = tex.size();
                        let oran = if boyut[1] > 0 {
                            boyut[0] as f32 / boyut[1] as f32
                        } else {
                            462.047 / 697.323
                        };
                        let h = r.height() - 6.0;
                        let w = (h * oran).min(r.width() - 6.0);
                        let h2 = (w / oran).min(h);
                        let ir = Rect::from_center_size(r.center(), egui::vec2(w, h2));
                        boyaci.image(
                            tex.id(),
                            ir,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    } else if self.gercek_icerik {
                        boyaci.text(
                            r.center(),
                            egui::Align2::CENTER_CENTER,
                            "yükleniyor…",
                            FontId::proportional(13.0),
                            Color32::GRAY,
                        );
                    } else {
                        let boyut = (r.width() / 3.0).min(54.0);
                        boyaci.text(
                            r.center(),
                            egui::Align2::CENTER_CENTER,
                            no.to_string(),
                            FontId::proportional(boyut),
                            p.vurgu,
                        );
                    }
                } else {
                    boyaci.text(
                        r.center(),
                        egui::Align2::CENTER_CENTER,
                        "BOŞ",
                        FontId::proportional(18.0),
                        Color32::GRAY,
                    );
                }
            }
            // Kat çizgisi (kesikli, kırmızı)
            let xo = rect.min.x + rect.width() / 2.0;
            let mut y = rect.min.y;
            while y < rect.max.y {
                boyaci.line_segment(
                    [Pos2::new(xo, y), Pos2::new(xo, (y + 9.0).min(rect.max.y))],
                    Stroke::new(1.6_f32, Color32::from_rgb(222, 64, 55)),
                );
                y += 16.0;
            }
        });
        // Alt gezinme satırı (Adobe sayfa denetimi): çerçevesiz düz satır.
        // Frame + yatay ortalama yükseklik alamayıp hiç görünmüyordu.
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let en = ui.available_width();
            ui.add_space(((en - 430.0) / 2.0).max(0.0));
            if ikon_dugme(ui, Ikon::Sol, self.yuz_idx > 0, "Önceki yüz") && self.yuz_idx > 0 {
                self.yuz_idx -= 1;
            }
            ui.label(
                RichText::new(format!("{} / {}", self.yuz_idx + 1, n))
                    .size(13.0)
                    .strong()
                    .color(p.canvas_metin),
            );
            if ikon_dugme(ui, Ikon::Sag, self.yuz_idx + 1 < n, "Sonraki yüz") && self.yuz_idx + 1 < n {
                self.yuz_idx += 1;
            }
            ui.separator();
            ikon_boyut(ui, Ikon::Buyut, 16.0, p.canvas_metin);
            ui.add_sized(
                [150.0, 20.0],
                egui::Slider::new(&mut self.olcek, 0.5..=1.6).show_value(false),
            );
            ui.label(
                RichText::new(format!("{:.0}%", self.olcek * 100.0))
                    .size(11.5)
                    .color(p.canvas_metin),
            );
            if dugme(ui, None, "Sığdır", Dugme::Hayalet, true, "Ölçeği sayfaya sığdırır") {
                self.olcek = 1.0;
            }
        });
        if self.plan_acik {
            ui.add_space(6.0);
            Frame::new()
                .fill(p.panel)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(10))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(128.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.label(RichText::new(&self.plan).size(11.5).monospace().color(p.metin));
                        });
                });
        }
    }

    fn bos_sahne(&mut self, ui: &mut Ui, ctx: &Context, p: &Palet) {
        // plan_acik düğmesi boş sahnede de çalışsın diye bilgi satırı her durumda çizilir
        ui.horizontal(|ui| {
            ui.label(RichText::new("Kitapçık Önizlemesi").size(13.0).strong().color(p.canvas_metin));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if dugme(ui, None, if self.plan_acik { "Planı gizle" } else { "Planı göster" }, Dugme::Hayalet, true, "") {
                    self.plan_acik = !self.plan_acik;
                }
            });
        });
        let yukseklik = ui.available_height();
        ui.add_space((yukseklik / 2.0 - 110.0).max(10.0));
        ui.vertical_centered(|ui| {
            ikon_boyut(ui, Ikon::Kitap, 88.0, p.soluk);
            ui.add_space(10.0);
            let (baslik, alt) = if self.kip != Kip::Kitapcik {
                (
                    "Yüz önizlemesi yok".to_string(),
                    "Bu kip için önizleme yalnızca Kitapçık modundadır. Baskı PDF'i üretmek için sağdaki düğmeleri kullanın.".to_string(),
                )
            } else if !self.plan.is_empty() && self.toplam.is_some() {
                (self.plan.clone(), "Ayarları düzeltip yeniden deneyin.".to_string())
            } else {
                (
                    "Kitapçık yüzleri için bir PDF seçin".to_string(),
                    "PDF'i seçer seçmez sayfalar A4 yüzlerine dizilir.".to_string(),
                )
            };
            ui.label(RichText::new(baslik).size(18.0).strong().color(p.canvas_metin));
            ui.add_space(4.0);
            ui.label(RichText::new(alt).size(13.0).color(p.canvas_metin));
            if self.girdi.is_empty() {
                ui.add_space(14.0);
                if dugme(ui, Some(Ikon::Klasor), "PDF Seç…", Dugme::Birincil, true, "") {
                    self.pdf_sec(ctx);
                }
            }
        });
        if self.plan_acik && !self.plan.is_empty() {
            ui.add_space(8.0);
            ui.label(RichText::new(&self.plan).size(12.0).monospace().color(p.canvas_metin));
        }
    }

    fn kaynak_sahnesi(&mut self, ctx: &Context, ui: &mut Ui) {
        self.sahne_temeli(ui);
        self.kaynak_goruntuler(ctx);
        let p = self.p();
        let Some(toplam) = self.toplam else {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                ikon_boyut(ui, Ikon::Izgara, 64.0, p.soluk);
                ui.add_space(8.0);
                ui.label(RichText::new("Önce Kaynak PDF seçin").size(17.0).strong().color(p.canvas_metin));
                if dugme(ui, Some(Ikon::Klasor), "PDF Seç…", Dugme::Birincil, true, "") {
                    self.pdf_sec(ctx);
                }
            });
            return;
        };
        let adet = self.kaynak_adet();
        Frame::new()
            .fill(p.panel)
            .stroke(Stroke::new(1.0_f32, p.sinir))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Sayfalar").size(13.0).strong().color(p.metin));
                    let ilk = self.kaynak_bas;
                    let son = (ilk + adet - 1).min(toplam as usize);
                    if ikon_dugme(ui, Ikon::Sol, ilk > 1, "Önceki sayfalar") {
                        self.kaynak_bas = ilk.saturating_sub(adet).max(1);
                    }
                    ui.label(RichText::new(format!("{ilk}–{son} / {toplam}")).size(13.0).strong().color(p.metin));
                    if ikon_dugme(ui, Ikon::Sag, son < toplam as usize, "Sonraki sayfalar") {
                        self.kaynak_bas = son + 1;
                    }
                });
                // İkinci satır: tek satıra sığmayan denetimler pencere daralınca taşıyordu.
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut self.kaynak_sutun).range(2..=8).prefix("Sütun "));
                    ui.add(egui::DragValue::new(&mut self.kaynak_satir).range(1..=4).prefix("Satır "));
                    if dugme(ui, Some(Ikon::Sil), "Önbelleği temizle", Dugme::Hayalet, true, "Görüntü önbelleğini boşaltır") {
                        self.onbellek_temizle(ctx);
                        self.kaynak_hata = false;
                        self.gunluk("Görüntü önbelleği temizlendi.");
                    }
                });
                ui.label(
                    RichText::new("Sayfaya tıklayarak seçimi değiştirin (mavi çerçeve + işaret = seçili). Küçük resimler 24 dpi, bellek sınırlı.")
                        .size(11.0)
                        .color(p.soluk),
                );
            });
        ui.add_space(8.0);
        let sutun = self.kaynak_sutun.max(2);
        let satir = self.kaynak_satir.max(1);
        let bosluk = 8.0_f32;
        let hucre_w = (ui.available_width() - bosluk * (sutun as f32 - 1.0)) / sutun as f32;
        let hucre_h = (ui.available_height() - bosluk * (satir as f32 - 1.0)) / satir as f32;
        let oran = 697.323 / 462.047;
        let img_w = (hucre_w - 12.0).max(20.0);
        let img_h = (hucre_h - 30.0).min(img_w / oran).max(20.0);
        let ilk = self.kaynak_bas;
        let son = (ilk + adet - 1).min(toplam as usize);
        egui::Grid::new("kaynak-grid")
            .num_columns(sutun)
            .spacing(egui::vec2(bosluk, bosluk))
            .show(ui, |ui| {
                for n in ilk..=son {
                    let n32 = n as u32;
                    let secili = self.secili.contains(&n32);
                    let stroke = if secili {
                        Stroke::new(2.5_f32, p.vurgu)
                    } else {
                        Stroke::new(1.0_f32, p.sinir)
                    };
                    let boyut = egui::vec2(img_w, img_h);
                    let card = Frame::new()
                        .fill(Color32::WHITE)
                        .inner_margin(Margin::same(5))
                        .corner_radius(CornerRadius::same(6))
                        .stroke(stroke)
                        .show(ui, |ui| {
                            ui.vertical(|ui| {
                                if let Some(tex) = self.kaynak_tex.get(&n32) {
                                    let img = egui::Image::new(egui::load::SizedTexture::new(
                                        tex.id(),
                                        boyut,
                                    ))
                                    .fit_to_exact_size(boyut);
                                    if ui.add(img).clicked() {
                                        self.sayfa_cevir(n32);
                                    }
                                } else {
                                    ui.allocate_space(boyut);
                                }
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(format!("{n}")).strong().size(12.0).color(Color32::from_rgb(34, 34, 34)));
                                    if secili {
                                        ui.label(RichText::new("seçili").size(10.0).color(p.vurgu));
                                    }
                                });
                            });
                        });
                    if card.response.clicked() && !self.kaynak_tex.contains_key(&n32) {
                        self.sayfa_cevir(n32);
                    }
                    if secili {
                        let rozet = card.response.rect;
                        let boyaci = ui.painter_at(rozet);
                        let merkez = Pos2::new(rozet.max.x - 11.0, rozet.min.y + 11.0);
                        boyaci.circle_filled(merkez, 9.0, p.vurgu);
                        boyaci.line_segment(
                            [merkez + egui::vec2(-4.5, 0.2), merkez + egui::vec2(-1.2, 3.4)],
                            Stroke::new(1.8_f32, Color32::WHITE),
                        );
                        boyaci.line_segment(
                            [merkez + egui::vec2(-1.2, 3.4), merkez + egui::vec2(4.6, -3.4)],
                            Stroke::new(1.8_f32, Color32::WHITE),
                        );
                    }
                }
            });
    }

    fn kilavuz_sahnesi(&self, ui: &mut Ui) {
        self.sahne_temeli(ui);
        let p = self.p();
        egui::ScrollArea::vertical()
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_width(ui.available_width() - 24.0);
                ui.add_space(8.0);
                for (ikon, baslik, metin) in [
                    (Ikon::Klasor, "1  Dosya", "PDF seçin; çıktı adı otomatik dolar."),
                    (Ikon::Izgara, "2  Sayfa seçimi", "hepsi • 1-40,45 • 1-40:tek. Kaynak PDF sekmesinden tıklayarak da seçin."),
                    (Ikon::Kitap, "3  Dizilim", "Kitapçık / 2-up / düz; fasikül 0 (tek parça) ya da 16/20/28/32."),
                    (Ikon::Kitap, "4  Önizleme", "Kitapçık: ÖN/ARKA yüz, SOL/SAĞ kaynak sayfa, kat çizgisi. Gerçek içerik kutusu baskı görüntüsünü gösterir."),
                    (Ikon::Yazdir, "5  Baskı", "PDF Üret → yazıcı → Kısa kenar duplex → Yazdır. Sürücüde A4 / Yatay / %100. Siyah-beyaz seçilirse gri PDF üretilir."),
                    (Ikon::Katla, "6  Katlama", "Yaprakları üst üste koyun, ortadan katlayın, sırttan tel zımba."),
                ] {
                    Frame::new()
                        .fill(p.kart)
                        .stroke(Stroke::new(1.0_f32, p.sinir))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(12))
                        .outer_margin(Margin::symmetric(6, 4))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ikon_boyut(ui, ikon, 20.0, p.vurgu);
                                ui.label(RichText::new(baslik).size(14.5).strong().color(p.metin));
                            });
                            ui.label(RichText::new(metin).size(13.0).color(p.soluk));
                        });
                }
                ui.add_space(4.0);
                ui.collapsing(RichText::new("Tam kılavuz metni").color(p.metin), |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(320.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.label(RichText::new(kilavuz::METIN).size(12.0).monospace().color(p.soluk));
                        });
                });
                ui.add_space(12.0);
            });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.kurulum_kontrol();
        self.ust_bar(ctx);
        self.alt_bar(ctx);
        self.sol_ray(ctx);
        self.sag_panel(ctx);
        egui::CentralPanel::default().show(ctx, |ui| match self.sekme {
            Sekme::Kitapcik => self.kitapcik_sahnesi(ctx, ui),
            Sekme::Kaynak => self.kaynak_sahnesi(ctx, ui),
            Sekme::Kilavuz => self.kilavuz_sahnesi(ui),
        });
    }
}

/// Durum çubuğu noktası: hazır (yeşil) / üretilecek (sarı) / boş (soluk).
fn durum_bilgisi(app: &App) -> (Color32, &'static str) {
    let p = palet(app.koyu);
    if app.girdi.is_empty() {
        (p.soluk, "PDF seçilmedi")
    } else if app.cikti_guncel {
        (p.yesil, "Baskı PDF'i hazır")
    } else {
        (p.uyari, "Baskı PDF'i üretilecek")
    }
}

fn durum_satiri(ui: &mut Ui, app: &App, p: &Palet) {
    let (renk, metin) = durum_bilgisi(app);
    ui.horizontal(|ui| {
        nokta(ui, renk);
        ui.label(RichText::new(metin).size(11.5).color(p.metin));
    });
    if !app.girdi.is_empty() && !app.cikti_guncel {
        ui.label(
            RichText::new("Yazdır'a basınca baskı PDF'i önce yeniden üretilir.")
                .size(10.5)
                .color(p.soluk),
        );
    }
}

// ------------------------------ bileşenler ----------------------------------

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ikon {
    Klasor,
    Belge,
    Kaydet,
    Indir,
    Yazdir,
    Yenile,
    Kitap,
    Izgara,
    Kilavuz,
    Gunes,
    Ay,
    Yari,
    Sol,
    Sag,
    Buyut,
    Uyari,
    Katla,
    DisariAc,
    Sil,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Dugme {
    Birincil,
    BirincilBuyuk,
    Ikincil,
    IkincilBuyuk,
    Hayalet,
}

/// Küçük durum noktası (● glifi varsayılan fontta kutu çıkıyordu; nokta çizilir).
fn nokta(ui: &mut Ui, renk: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
    ui.painter_at(rect).circle_filled(rect.center(), 3.5, renk);
}

/// Boyuta göre yer ayırır ve simgeyi çizer (yalnız gösterim).
fn ikon_boyut(ui: &mut Ui, ikon: Ikon, boyut: f32, renk: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(boyut, boyut), egui::Sense::hover());
    let boyaci = ui.painter_at(rect);
    ikon_ciz(&boyaci, rect, ikon, renk);
}

/// Kompakt simge düğmesi (32×32): tema, yenile, gezinme okları.
fn ikon_dugme(ui: &mut Ui, ikon: Ikon, etkin: bool, ipucu: &str) -> bool {
    let p = palet(ui.visuals().dark_mode);
    let boyut = egui::vec2(32.0, 32.0);
    let (rect, resp) = ui.allocate_exact_size(boyut, egui::Sense::click());
    let dolu = if resp.is_pointer_button_down_on() {
        p.kart2
    } else if resp.hovered() {
        p.sinir
    } else {
        Color32::TRANSPARENT
    };
    let boyaci = ui.painter_at(rect);
    if resp.hovered() || resp.is_pointer_button_down_on() {
        boyaci.rect_filled(rect, CornerRadius::same(6), dolu);
    }
    let renk = if etkin { p.metin } else { p.soluk.gamma_multiply(0.6) };
    ikon_ciz(&boyaci, rect.shrink(7.0), ikon, renk);
    if etkin && resp.hovered() {
        resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    if !ipucu.is_empty() {
        resp.clone().on_hover_text(ipucu);
    }
    etkin && resp.clicked()
}

/// Sol raydaki büyük sekmeli düğme: simge + altında küçük etiket.
fn ray_dugmesi(ui: &mut Ui, ikon: Ikon, etiket: &str, secili: bool, p: &Palet) -> bool {
    // Genişlik panelin gerçek iç genişliği; sabit 56 panel kenar payıyla taşıyordu.
    let boyut = egui::vec2(ui.available_width().max(40.0), 54.0);
    let (rect, resp) = ui.allocate_exact_size(boyut, egui::Sense::click());
    let boyaci = ui.painter_at(rect);
    if secili {
        boyaci.rect_filled(rect, CornerRadius::same(0), p.kart);
        boyaci.rect_filled(
            Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height())),
            CornerRadius::same(0),
            p.vurgu,
        );
    } else if resp.hovered() {
        boyaci.rect_filled(rect, CornerRadius::same(0), p.kart);
    }
    let renk = if secili { Color32::WHITE } else { p.soluk };
    let ikon_rect = Rect::from_center_size(
        Pos2::new(rect.center().x, rect.min.y + 19.0),
        egui::vec2(22.0, 22.0),
    );
    ikon_ciz(&boyaci, ikon_rect, ikon, renk);
    boyaci.text(
        Pos2::new(rect.center().x, rect.max.y - 13.0),
        egui::Align2::CENTER_CENTER,
        etiket,
        FontId::proportional(9.5),
        renk,
    );
    if resp.hovered() {
        resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
        resp.clone().on_hover_text(etiket);
    }
    resp.clicked()
}

/// Metinli düğme: birincil (mavi), ikincil (panel kartı), hayalet (yalnız metin+simge).
fn dugme(
    ui: &mut Ui,
    ikon: Option<Ikon>,
    metin: &str,
    stil: Dugme,
    etkin: bool,
    ipucu: &str,
) -> bool {
    let p = palet(ui.visuals().dark_mode);
    let buyuk = matches!(stil, Dugme::BirincilBuyuk | Dugme::IkincilBuyuk);
    let font = FontId::proportional(if buyuk { 15.0 } else { 13.5 });
    let metin_gen = ui
        .ctx()
        .fonts(|f| f.layout_no_wrap(metin.to_owned(), font.clone(), Color32::WHITE).size().x);
    let ikon_gen = if ikon.is_some() { 26.0 } else { 0.0 };
    let yukseklik = if buyuk { 38.0 } else { 33.0 };
    let genislik = if buyuk {
        ui.available_width().max(120.0)
    } else {
        metin_gen + ikon_gen + 28.0
    };
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(genislik, yukseklik),
        if etkin { egui::Sense::click() } else { egui::Sense::hover() },
    );
    let boyaci = ui.painter_at(rect);
    let basili = resp.is_pointer_button_down_on();
    let (dolgu, sinir, yazi) = match stil {
        Dugme::Birincil | Dugme::BirincilBuyuk => {
            let dolgu = if basili {
                p.vurgu_a
            } else if resp.hovered() {
                p.vurgu_u
            } else {
                p.vurgu
            };
            (dolgu, Stroke::NONE, Color32::WHITE)
        }
        Dugme::Ikincil | Dugme::IkincilBuyuk => {
            let dolgu = if basili {
                p.sinir
            } else if resp.hovered() {
                p.kart
            } else {
                p.kart2
            };
            (dolgu, Stroke::new(1.0_f32, p.sinir), p.metin)
        }
        Dugme::Hayalet => {
            let dolgu = if resp.hovered() && etkin {
                p.kart2
            } else {
                Color32::TRANSPARENT
            };
            (dolgu, Stroke::NONE, p.metin)
        }
    };
    let yazi = if etkin { yazi } else { yazi.gamma_multiply(0.5) };
    boyaci.rect(rect, CornerRadius::same(7), dolgu, sinir, egui::StrokeKind::Middle);
    let toplam = metin_gen + ikon_gen;
    let mut x = rect.center().x - toplam / 2.0;
    if let Some(ik) = ikon {
        let ir = Rect::from_min_size(Pos2::new(x, rect.center().y - 9.0), egui::vec2(18.0, 18.0));
        ikon_ciz(&boyaci, ir, ik, yazi);
        x += ikon_gen;
    }
    boyaci.text(
        Pos2::new(x, rect.center().y),
        egui::Align2::LEFT_CENTER,
        metin,
        font,
        yazi,
    );
    if etkin && resp.hovered() {
        resp.clone().on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    if !ipucu.is_empty() {
        resp.clone().on_hover_text(ipucu);
    }
    etkin && resp.clicked()
}

/// Bölüm kartı: başlık (simge + ad) ve içerik.
fn bolum(
    ui: &mut Ui,
    ikon: Ikon,
    baslik: &str,
    p: &Palet,
    app: &mut App,
    icerik: impl FnOnce(&mut Ui, &mut App),
) {
    Frame::new()
        .fill(p.kart)
        .stroke(Stroke::new(1.0_f32, p.sinir))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::same(9))
        .outer_margin(Margin::symmetric(0, 3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ikon_boyut(ui, ikon, 17.0, p.soluk);
                ui.label(RichText::new(baslik).size(13.0).strong().color(p.metin));
            });
            ui.add_space(3.0);
            icerik(ui, app);
        });
}

/// Segmentli seçim denetimi (Adobe tarzı): tek satırda seçenekler, seçili mavi.
fn segmentli(
    ui: &mut Ui,
    secenekler: &[(&str, Option<Ikon>)],
    secili: Option<usize>,
    p: &Palet,
) -> Option<usize> {
    let n = secenekler.len().max(1);
    let genislik = ui.available_width();
    let yukseklik = 32.0;
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(genislik, yukseklik),
        egui::Sense::click(),
    );
    let boyaci = ui.painter_at(rect);
    boyaci.rect(
        rect,
        CornerRadius::same(7),
        p.kart2,
        Stroke::new(1.0_f32, p.sinir),
        egui::StrokeKind::Middle,
    );
    let ic = rect.shrink2(egui::vec2(2.0, 2.0));
    let seg_w = ic.width() / n as f32;
    let imlec = resp
        .interact_pointer_pos()
        .or_else(|| ui.ctx().input(|i| i.pointer.latest_pos()));
    let hover_idx = imlec.and_then(|pos| {
        if ic.contains(pos) {
            Some(((pos.x - ic.min.x) / seg_w).floor() as usize)
        } else {
            None
        }
    });
    let font = FontId::proportional(13.0);
    for (i, (metin, ikon)) in secenekler.iter().enumerate() {
        let seg = Rect::from_min_size(
            Pos2::new(ic.min.x + i as f32 * seg_w, ic.min.y),
            egui::vec2(seg_w, ic.height()),
        );
        let aktif = secili == Some(i);
        if aktif {
            boyaci.rect_filled(seg, CornerRadius::same(5), p.vurgu);
        } else if hover_idx == Some(i) {
            boyaci.rect_filled(seg, CornerRadius::same(5), p.kart);
        }
        let yazi = if aktif { Color32::WHITE } else { p.metin };
        let ikon_renk = if aktif { Color32::WHITE } else { p.soluk };
        let metin_gen = ui
            .ctx()
            .fonts(|f| f.layout_no_wrap(metin.to_string(), font.clone(), yazi).size().x);
        let ikon_gen = if ikon.is_some() { 22.0 } else { 0.0 };
        let mut x = seg.center().x - (metin_gen + ikon_gen) / 2.0;
        if let Some(ik) = ikon {
            let ir = Rect::from_min_size(
                Pos2::new(x, seg.center().y - 8.0),
                egui::vec2(16.0, 16.0),
            );
            ikon_ciz(&boyaci, ir, *ik, ikon_renk);
            x += ikon_gen;
        }
        boyaci.text(
            Pos2::new(x, seg.center().y),
            egui::Align2::LEFT_CENTER,
            *metin,
            font.clone(),
            yazi,
        );
    }
    if resp.clicked() {
        hover_idx
    } else {
        None
    }
}

// ------------------------------ simgeler ------------------------------------

/// Çizgi simgeler: kare alanda 0..1 arasında çizilir, renk çağrıdan gelir.
fn ikon_ciz(boyaci: &egui::Painter, rect: Rect, ikon: Ikon, renk: Color32) {
    let s = rect.width().min(rect.height());
    let o = rect.min;
    let pos = |x: f32, y: f32| Pos2::new(o.x + x * s, o.y + y * s);
    let k = (s / 18.0).clamp(0.85, 1.9) * 1.5;
    let kalin = |c: f32| Stroke::new(k * c, renk);
    let seg = |a: Pos2, b: Pos2| boyaci.line_segment([a, b], kalin(1.0));
    let cizgi = |pts: &[(f32, f32)]| {
        for w in pts.windows(2) {
            seg(pos(w[0].0, w[0].1), pos(w[1].0, w[1].1));
        }
    };
    let kare = |x1: f32, y1: f32, x2: f32, y2: f32| {
        cizgi(&[(x1, y1), (x2, y1), (x2, y2), (x1, y2), (x1, y1)]);
    };
    match ikon {
        Ikon::Klasor => {
            cizgi(&[
                (0.08, 0.30),
                (0.38, 0.30),
                (0.47, 0.40),
                (0.92, 0.40),
                (0.92, 0.82),
                (0.08, 0.82),
                (0.08, 0.30),
            ]);
        }
        Ikon::Belge => {
            kare(0.27, 0.10, 0.73, 0.90);
            cizgi(&[(0.60, 0.10), (0.60, 0.27), (0.73, 0.27)]);
            cizgi(&[(0.37, 0.45), (0.63, 0.45)]);
            cizgi(&[(0.37, 0.60), (0.63, 0.60)]);
            cizgi(&[(0.37, 0.75), (0.55, 0.75)]);
        }
        Ikon::Kaydet | Ikon::Indir => {
            cizgi(&[(0.50, 0.10), (0.50, 0.60)]);
            cizgi(&[(0.33, 0.46), (0.50, 0.64), (0.67, 0.46)]);
            cizgi(&[(0.16, 0.70), (0.16, 0.88), (0.84, 0.88), (0.84, 0.70)]);
        }
        Ikon::Yazdir => {
            kare(0.31, 0.08, 0.69, 0.36);
            kare(0.16, 0.32, 0.84, 0.68);
            cizgi(&[(0.31, 0.62), (0.31, 0.92), (0.69, 0.92), (0.69, 0.62)]);
            seg(pos(0.24, 0.78), pos(0.76, 0.78));
            boyaci.circle_filled(pos(0.75, 0.45), s * 0.038, renk);
        }
        Ikon::Yenile => {
            let merkez = pos(0.5, 0.5);
            let r = s * 0.31;
            let mut onceki: Option<Pos2> = None;
            let mut son: Option<Pos2> = None;
            for i in 0..=18 {
                let a = (55.0f32 + i as f32 * (275.0 / 18.0)).to_radians();
                let p = merkez + egui::vec2(a.cos(), a.sin()) * r;
                if let Some(q) = onceki {
                    boyaci.line_segment([q, p], kalin(1.0));
                }
                onceki = Some(p);
                son = Some(p);
            }
            if let (Some(u), Some(b)) = (onceki, son) {
                let _ = b;
                let radyal = (u - merkez).normalized();
                let teget = egui::vec2(-radyal.y, radyal.x);
                let uc = u - teget * s * 0.20;
                seg(uc, u + radyal * s * 0.10 + teget * s * 0.02);
                seg(uc, u - radyal * s * 0.10 - teget * s * 0.04);
            }
        }
        Ikon::Kitap | Ikon::Katla => {
            cizgi(&[(0.50, 0.24), (0.15, 0.17), (0.15, 0.83), (0.50, 0.76), (0.50, 0.24)]);
            cizgi(&[(0.50, 0.24), (0.85, 0.17), (0.85, 0.83), (0.50, 0.76)]);
            let soluk = renk.gamma_multiply(0.55);
            for y in [0.38f32, 0.52, 0.66] {
                boyaci.line_segment(
                    [pos(0.24, y), pos(0.42, y - 0.02)],
                    Stroke::new(k * 0.75, soluk),
                );
                boyaci.line_segment(
                    [pos(0.58, y - 0.02), pos(0.76, y)],
                    Stroke::new(k * 0.75, soluk),
                );
            }
            let mut y = 0.24f32;
            while y < 0.76 {
                boyaci.line_segment(
                    [pos(0.5, y), pos(0.5, (y + 0.07).min(0.76))],
                    Stroke::new(k * 0.9, Color32::from_rgb(232, 72, 60)),
                );
                y += 0.14;
            }
        }
        Ikon::Izgara => {
            kare(0.15, 0.15, 0.44, 0.44);
            kare(0.56, 0.15, 0.85, 0.44);
            kare(0.15, 0.56, 0.44, 0.85);
            kare(0.56, 0.56, 0.85, 0.85);
        }
        Ikon::Kilavuz => {
            boyaci.circle_stroke(pos(0.5, 0.5), s * 0.38, kalin(1.0));
            boyaci.text(
                pos(0.5, 0.52),
                egui::Align2::CENTER_CENTER,
                "?",
                FontId::proportional(s * 0.48),
                renk,
            );
        }
        Ikon::Gunes => {
            boyaci.circle_stroke(pos(0.5, 0.5), s * 0.20, kalin(1.0));
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                let d1 = egui::vec2(a.cos(), a.sin());
                seg(
                    pos(0.5, 0.5) + d1 * s * 0.30,
                    pos(0.5, 0.5) + d1 * s * 0.42,
                );
            }
        }
        Ikon::Ay => {
            let mut pts: Vec<Pos2> = Vec::new();
            let dis = pos(0.52, 0.5);
            for i in 0..=14 {
                let a = (62.0f32 - i as f32 * (236.0 / 14.0)).to_radians();
                pts.push(dis + egui::vec2(a.cos(), a.sin()) * s * 0.36);
            }
            let ic_m = pos(0.63, 0.5);
            for i in 0..=14 {
                let a = (-62.0f32 + i as f32 * (236.0 / 14.0)).to_radians();
                pts.push(ic_m + egui::vec2(a.cos(), a.sin()) * s * 0.30);
            }
            boyaci.add(egui::epaint::Shape::convex_polygon(pts, renk, Stroke::NONE));
        }
        Ikon::Yari => {
            let merkez = pos(0.5, 0.5);
            boyaci.circle_stroke(merkez, s * 0.34, kalin(1.0));
            let mut pts: Vec<Pos2> = vec![merkez];
            for i in 0..=10 {
                let a = (-90.0f32 + i as f32 * 18.0).to_radians();
                pts.push(merkez + egui::vec2(a.cos(), a.sin()) * s * 0.34);
            }
            boyaci.add(egui::epaint::Shape::convex_polygon(pts, renk, Stroke::NONE));
        }
        Ikon::Sol => cizgi(&[(0.63, 0.20), (0.36, 0.50), (0.63, 0.80)]),
        Ikon::Sag => cizgi(&[(0.37, 0.20), (0.64, 0.50), (0.37, 0.80)]),
        Ikon::Buyut => {
            boyaci.circle_stroke(pos(0.42, 0.42), s * 0.26, kalin(1.1));
            boyaci.line_segment(
                [pos(0.60, 0.60), pos(0.85, 0.85)],
                Stroke::new(k * 1.4, renk),
            );
        }
        Ikon::Uyari => {
            cizgi(&[(0.50, 0.14), (0.86, 0.82), (0.14, 0.82), (0.50, 0.14)]);
            boyaci.text(
                pos(0.5, 0.69),
                egui::Align2::CENTER_CENTER,
                "!",
                FontId::proportional(s * 0.36),
                renk,
            );
        }
        Ikon::DisariAc => {
            cizgi(&[(0.32, 0.42), (0.32, 0.84), (0.84, 0.84), (0.84, 0.42)]);
            cizgi(&[(0.54, 0.46), (0.82, 0.18)]);
            cizgi(&[(0.64, 0.18), (0.82, 0.18), (0.82, 0.36)]);
        }
        Ikon::Sil => {
            cizgi(&[(0.18, 0.28), (0.82, 0.28)]);
            cizgi(&[(0.42, 0.28), (0.42, 0.17), (0.58, 0.17), (0.58, 0.28)]);
            cizgi(&[(0.27, 0.28), (0.33, 0.88), (0.67, 0.88), (0.73, 0.28)]);
            cizgi(&[(0.43, 0.45), (0.43, 0.72)]);
            cizgi(&[(0.57, 0.45), (0.57, 0.72)]);
        }
    }
}

// ------------------------------ tema ----------------------------------------

#[derive(Clone, Copy)]
struct Palet {
    ust: Color32,
    ray: Color32,
    panel: Color32,
    kart: Color32,
    kart2: Color32,
    sinir: Color32,
    metin: Color32,
    soluk: Color32,
    vurgu: Color32,
    vurgu_u: Color32,
    vurgu_a: Color32,
    canvas: Color32,
    canvas_metin: Color32,
    uyari: Color32,
    yesil: Color32,
}

fn palet(koyu: bool) -> Palet {
    let vurgu = Color32::from_rgb(38, 128, 235); // Adobe mavisi
    if koyu {
        Palet {
            ust: Color32::from_rgb(35, 35, 35),
            ray: Color32::from_rgb(31, 31, 31),
            panel: Color32::from_rgb(42, 42, 42),
            kart: Color32::from_rgb(51, 51, 51),
            kart2: Color32::from_rgb(63, 63, 63),
            sinir: Color32::from_rgb(82, 82, 82),
            metin: Color32::from_rgb(237, 237, 237),
            soluk: Color32::from_rgb(170, 170, 170),
            vurgu,
            vurgu_u: Color32::from_rgb(32, 132, 240),
            vurgu_a: Color32::from_rgb(18, 98, 196),
            canvas: Color32::from_rgb(82, 82, 82),
            canvas_metin: Color32::from_rgb(240, 240, 240),
            uyari: Color32::from_rgb(232, 161, 58),
            yesil: Color32::from_rgb(53, 178, 111),
        }
    } else {
        Palet {
            ust: Color32::from_rgb(250, 250, 250),
            ray: Color32::from_rgb(238, 238, 238),
            panel: Color32::from_rgb(245, 245, 245),
            kart: Color32::WHITE,
            kart2: Color32::from_rgb(232, 232, 232),
            sinir: Color32::from_rgb(205, 205, 205),
            metin: Color32::from_rgb(34, 34, 34),
            soluk: Color32::from_rgb(110, 110, 110),
            vurgu,
            vurgu_u: Color32::from_rgb(32, 132, 240),
            vurgu_a: Color32::from_rgb(18, 98, 196),
            canvas: Color32::from_rgb(201, 201, 201),
            canvas_metin: Color32::from_rgb(45, 45, 45),
            uyari: Color32::from_rgb(176, 116, 18),
            yesil: Color32::from_rgb(20, 150, 90),
        }
    }
}

fn gorsel(koyu: bool) -> egui::Visuals {
    let p = palet(koyu);
    let mut g = if koyu {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    g.window_fill = p.panel;
    g.panel_fill = p.panel;
    g.faint_bg_color = p.kart;
    g.widgets.noninteractive.bg_fill = p.kart;
    g.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.sinir);
    g.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.soluk);
    g.widgets.inactive.bg_fill = p.kart2;
    g.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.sinir);
    g.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.metin);
    g.widgets.hovered.bg_fill = p.kart;
    g.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.vurgu);
    g.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.metin);
    g.widgets.active.bg_fill = p.sinir;
    g.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.metin);
    g.selection.bg_fill = p.vurgu;
    g.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    g.hyperlink_color = p.vurgu;
    g
}

fn tema_uygula(ctx: &Context, koyu: bool) {
    ctx.set_visuals(gorsel(koyu));
    ctx.style_mut(|s| {
        s.text_styles.insert(egui::TextStyle::Heading, FontId::proportional(20.0));
        s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(14.0));
        s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(11.5));
        s.text_styles.insert(egui::TextStyle::Monospace, FontId::proportional(12.5));
        s.spacing.button_padding = egui::vec2(10.0, 6.0);
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
    });
}

fn logo_ciz(ui: &mut Ui, boyut: f32) {
    let (etk, ressam) = ui.allocate_painter(egui::vec2(boyut, boyut), egui::Sense::hover());
    let alan = etk.rect;
    let o = boyut / 256.0;
    let p = |x: f32, y: f32| alan.min + egui::vec2(x * o, y * o);
    ressam.rect_filled(alan, koshe((52.0 * o) as u8), Color32::from_rgb(38, 128, 235));
    for sx in [52.0, 132.0] {
        ressam.rect_filled(
            egui::Rect::from_min_max(p(sx, 72.0), p(sx + 72.0, 184.0)),
            koshe((8.0 * o).max(1.0) as u8),
            Color32::WHITE,
        );
    }
    for sx in [62.0, 142.0] {
        for (i, yy) in [94.0, 111.0, 128.0].iter().enumerate() {
            let gen = if i < 2 { 52.0 } else { 38.0 };
            ressam.rect_filled(
                egui::Rect::from_min_max(p(sx, *yy), p(sx + gen, yy + 7.0)),
                koshe((3.5 * o).max(1.0) as u8),
                Color32::from_rgb(160, 190, 224),
            );
        }
    }
    let mut y: f32 = 62.0;
    while y < 194.0 {
        ressam.line_segment(
            [p(128.0, y), p(128.0, (y + 10.0).min(194.0))],
            Stroke::new(5.0 * o, Color32::from_rgb(240, 90, 80)),
        );
        y += 18.0;
    }
}

fn koshe(r: u8) -> CornerRadius {
    CornerRadius {
        nw: r,
        ne: r,
        sw: r,
        se: r,
    }
}

fn ayar_dizini() -> PathBuf {
    #[cfg(windows)]
    {
        std::env::var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("KitapcikYazdir")
    }
    #[cfg(target_os = "linux")]
    {
        let taban = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."));
        taban.join("KitapcikYazdir")
    }
    #[cfg(target_os = "macos")]
    {
        let taban = std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join("Library").join("Application Support"))
            .unwrap_or_else(|| PathBuf::from("."));
        taban.join("KitapcikYazdir")
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        PathBuf::from(".").join("KitapcikYazdir")
    }
}

fn tema_yukle() -> bool {
    // Kayıt yoksa koyu tema (Adobe uygulamalarının varsayılanı).
    match std::fs::read_to_string(ayar_dizini().join("tema.txt")) {
        Ok(s) => s.trim() != "acik",
        Err(_) => true,
    }
}

fn tema_kaydet(koyu: bool) {
    let dz = ayar_dizini();
    let _ = std::fs::create_dir_all(&dz);
    let _ = std::fs::write(dz.join("tema.txt"), if koyu { "koyu" } else { "acik" });
}

/// Dosya kimliği: yol + boyut + değişiklik zamanı. Görüntü önbellekleri ve
/// geçici render dosyaları bu kimlik altında tutulur; yeni kitapta eski
/// sayfa görüntüleri asla yeniden kullanılamaz.
fn girdi_kimlik(yol: &Path) -> String {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    yol.to_string_lossy().hash(&mut h);
    if let Ok(m) = std::fs::metadata(yol) {
        m.len().hash(&mut h);
        if let Ok(z) = m.modified() {
            if let Ok(sure) = z.duration_since(std::time::UNIX_EPOCH) {
                sure.as_nanos().hash(&mut h);
            }
        }
    }
    format!("{:012x}", h.finish() & 0xffff_ffff_ffff)
}

// ------------------------------ render ---------------------------------------

/// pdftoppm P6 çıktısını egui dokusuna çevirir (yeni crate bağımlılığı yok).
fn ppm_color_image(d: &[u8]) -> Option<egui::ColorImage> {
    fn token(d: &[u8], i: &mut usize) -> Option<Vec<u8>> {
        loop {
            while *i < d.len() && d[*i].is_ascii_whitespace() {
                *i += 1;
            }
            if *i < d.len() && d[*i] == b'#' {
                while *i < d.len() && d[*i] != b'\n' {
                    *i += 1;
                }
                continue;
            }
            break;
        }
        let bas = *i;
        while *i < d.len() && !d[*i].is_ascii_whitespace() {
            *i += 1;
        }
        if bas == *i {
            return None;
        }
        Some(d[bas..*i].to_vec())
    }
    let mut i = 0;
    if token(d, &mut i)? != b"P6" {
        return None;
    }
    let w = String::from_utf8_lossy(&token(d, &mut i)?)
        .parse::<usize>()
        .ok()?;
    let h = String::from_utf8_lossy(&token(d, &mut i)?)
        .parse::<usize>()
        .ok()?;
    let max = String::from_utf8_lossy(&token(d, &mut i)?)
        .parse::<u16>()
        .ok()?;
    if w == 0 || h == 0 || max == 0 {
        return None;
    }
    if i < d.len() && d[i].is_ascii_whitespace() {
        i += 1;
    }
    let n = w.checked_mul(h)?.checked_mul(3)?;
    let ham = d.get(i..i.checked_add(n)?)?;
    let olcek = |b: u8| -> u8 {
        if max == 255 {
            b
        } else {
            ((b as u32 * 255) / max as u32) as u8
        }
    };
    let pikseller = ham
        .chunks_exact(3)
        .map(|c| egui::Color32::from_rgb(olcek(c[0]), olcek(c[1]), olcek(c[2])))
        .collect();
    Some(egui::ColorImage {
        size: [w, h],
        source_size: egui::vec2(w as f32, h as f32),
        pixels: pikseller,
    })
}

fn gecici_dizin(alt: &str, kimlik: &str, dpi: usize) -> std::io::Result<PathBuf> {
    let d = std::env::temp_dir()
        .join("kitapcik-gui")
        .join(format!("{kimlik}-{alt}-{dpi}"));
    std::fs::create_dir_all(&d)?;
    Ok(d)
}

fn render_tek(
    ctx: &Context,
    pdf: &str,
    kimlik: &str,
    sayfa: usize,
    dpi: usize,
    etiket: &str,
) -> Option<TextureHandle> {
    let dizin = gecici_dizin(etiket, kimlik, dpi).ok()?;
    let stem = dizin.join(format!("s{sayfa}"));
    let n = sayfa.to_string();
    let d = dpi.to_string();
    let cikti = std::process::Command::new("pdftoppm")
        .args([
            "-f",
            &n,
            "-l",
            &n,
            "-r",
            &d,
            "-singlefile",
            pdf,
            &stem.to_string_lossy(),
        ])
        .output()
        .ok()?;
    if !cikti.status.success() {
        return None;
    }
    let img = ppm_color_image(&std::fs::read(stem.with_extension("ppm")).ok()?)?;
    Some(ctx.load_texture(
        format!("{etiket}-{kimlik}-{sayfa}"),
        img,
        egui::TextureOptions::LINEAR,
    ))
}

fn render_coklu(
    ctx: &Context,
    pdf: &str,
    kimlik: &str,
    sayfalar: &[u32],
    dpi: usize,
    etiket: &str,
) -> Result<Vec<(u32, TextureHandle)>, String> {
    if sayfalar.is_empty() {
        return Ok(Vec::new());
    }
    let dizin = gecici_dizin(etiket, kimlik, dpi).map_err(|e| e.to_string())?;
    // Aynı kimlik altında eski PPM kalıntısı kalmasın; dizin bu dosyaya özeldir.
    if let Ok(ogeler) = std::fs::read_dir(&dizin) {
        for o in ogeler.flatten() {
            let p = o.path();
            if p.extension().is_some_and(|x| x == "ppm") {
                let _ = std::fs::remove_file(p);
            }
        }
    }
    let d = dpi.to_string();
    let mut sonuc = Vec::new();
    let araliklar: Vec<(usize, usize)> = {
        let mut v = Vec::new();
        let mut bas = 0usize;
        for i in 1..=sayfalar.len() {
            if i == sayfalar.len() || sayfalar[i] != sayfalar[i - 1] + 1 {
                v.push((bas, i - 1));
                bas = i;
            }
        }
        v
    };
    for (a, b) in araliklar {
        let ilk = sayfalar[a];
        let son = sayfalar[b];
        let f = ilk.to_string();
        let l = son.to_string();
        let prefix = dizin.join(format!("g{ilk}_{son}_"));
        let cikti = std::process::Command::new("pdftoppm")
            .args(["-f", &f, "-l", &l, "-r", &d, pdf, &prefix.to_string_lossy()])
            .output()
            .map_err(|e| format!("pdftoppm: {e}"))?;
        if !cikti.status.success() {
            return Err(String::from_utf8_lossy(&cikti.stderr).trim().to_string());
        }
        let ad = prefix
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let mut dosyalar: Vec<PathBuf> = std::fs::read_dir(&dizin)
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.extension().is_some_and(|x| x == "ppm")
                    && p.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .starts_with(&ad)
            })
            .collect();
        dosyalar.sort();
        for (i, yol) in dosyalar.into_iter().enumerate() {
            let n = ilk + i as u32;
            if let Some(img) = ppm_color_image(&std::fs::read(&yol).map_err(|e| e.to_string())?) {
                sonuc.push((
                    n,
                    ctx.load_texture(format!("kaynak-{kimlik}-{n}"), img, egui::TextureOptions::LINEAR),
                ));
            }
        }
    }
    Ok(sonuc)
}

fn duz_kopyala(girdi: &Path, cikti: &Path, secili: &[u32]) -> anyhow::Result<()> {
    use anyhow::Context;
    use lopdf::{Document, Object};
    let mut doc = Document::load(girdi).context("girdi açılamadı")?;
    let mut num_to_id = std::collections::BTreeMap::new();
    for (n, id) in doc.get_pages() {
        num_to_id.insert(n, id);
    }
    let root = doc.trailer.get(b"Root")?.as_reference()?;
    let pages_id = doc
        .get_object(root)?
        .as_dict()?
        .get(b"Pages")?
        .as_reference()?;
    let kids: Vec<Object> = secili
        .iter()
        .map(|n| Object::Reference(num_to_id[n]))
        .collect();
    let o = doc.get_object_mut(pages_id)?;
    let d = o.as_dict_mut()?;
    d.set("Kids", kids);
    d.set("Count", Object::Integer(secili.len() as i64));
    if let Some(p) = cikti.parent() {
        if !p.as_os_str().is_empty() {
            std::fs::create_dir_all(p)?;
        }
    }
    doc.save(cikti)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yuz_planı() {
        let mut a = App::default();
        a.toplam = Some(12);
        a.sayfalar = "hepsi".into();
        a.yenile();
        assert_eq!(a.yuzler.len(), 6);
        assert_eq!(a.yuzler[0].sol, Some(12));
        assert_eq!(a.yuzler[0].sag, Some(1));
        assert!(a.yuzler[0].on);
        assert_eq!(a.yuzler[5].sol, Some(6));
    }

    #[test]
    fn ayar_degisince_cikti_guncel_degil() {
        let mut a = App::default();
        a.toplam = Some(12);
        a.sayfalar = "hepsi".into();
        a.yenile();
        a.cikti_guncel = true;
        a.sayfalar = "1-4".into();
        a.yenile();
        assert!(!a.cikti_guncel);
    }

    #[test]
    fn yeni_girdi_ciktiyi_sifirlar() {
        let ctx = Context::default();
        let mut a = App::default();
        a.cikti = "/tmp/eski-kitap-kitapcik.pdf".into();
        a.cikti_guncel = true;
        let yol = Path::new(env!("CARGO_MANIFEST_DIR")).join("ornek-kitap.pdf");
        a.girdi_yukle(&ctx, yol);
        assert!(a.cikti.ends_with("ornek-kitap-kitapcik.pdf"), "cikti: {}", a.cikti);
        assert!(!a.cikti_guncel);
        assert_eq!(a.toplam, Some(12));
        assert!(a.yuz_tex.is_empty() && a.kaynak_tex.is_empty());
    }

    #[test]
    fn ppm_p6() {
        let d = b"P6\n2 1\n255\n\xff\x00\x00\x00\xff\x00";
        let img = ppm_color_image(d).unwrap();
        assert_eq!(img.size, [2, 1]);
        assert_eq!(img.pixels[0], Color32::RED);
        assert_eq!(img.pixels[1], Color32::GREEN);
    }
}

fn main() -> eframe::Result<()> {
    let sec = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1240.0, 820.0])
            .with_min_inner_size([880.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Kitapçık Yazdır — A4'e 2×A5",
        sec,
        Box::new(|cc| {
            let mut a = App::default();
            // `kitapcik-gui kitap.pdf` ile doğrudan dosyayla aç (dosya yöneticisi ilişkisi).
            if let Some(p) = std::env::args().nth(1) {
                let yol = PathBuf::from(&p);
                if yol.is_file() {
                    a.girdi_yukle(&cc.egui_ctx, yol);
                }
            }
            cc.egui_ctx.set_visuals_of(egui::Theme::Dark, gorsel(true));
            cc.egui_ctx
                .set_visuals_of(egui::Theme::Light, gorsel(false));
            tema_uygula(&cc.egui_ctx, a.koyu);
            Ok(Box::new(a) as Box<dyn eframe::App>)
        }),
    )
}

