# Tessera UI (`.tess`) Dil Standardı — v0.1

**Temel Felsefe:** `.tess` bir programlama dili değil, bildirimsel (declarative) bir arayüz ve görünüm tarif dilidir. İş mantığı ve ağır hesaplamalar Rust tarafında kalır; `.tess` sadece *"ekranda ne görünecek, nerede duracak ve etkileşimde nasıl tepki verecek?"* sorusunu yanıtlar.

## 1. Tek Temel Sözdizimi Kuralı

Dil boyunca öğrenilmesi gereken tek yapı şudur:

```tess
eleman(argüman) {
    özellik: değer
    alt_eleman { ... }
}
```

- HTML gibi kapanış etiketi (`</tag>`) yoktur.
- Noktalı virgül (`;`) zorunlu değildir. Satır sonu ayırıcı olarak yeterlidir. Aynı satırda birden fazla özellik yazılacaksa virgül (`,`) kullanılır.
- İki nokta (`:`) olan satırlar özellik (property), süslü parantez (`{`) açan bloklar ise alt eleman veya durum bloğudur.
- Yorum satırları `//` ile başlar.

## 2. Doğal İsimlendirme ve Soyutlama

Win32/DWM gibi düşük seviyeli motor detayları (`WM_NCHITTEST`, `hit_test: client` vb.) dile sızdırılmaz. Her kavram ne işe yaradığını söyleyen anlaşılır bir isim alır:

- Pencere sürükleme alanı için: `draggable: true`
- Tıklanabilir elemanlar (`button`, `slider`, vb.) sürükleme alanını otomatik olarak ezer; geliştiricinin ayrıca bir şey yazması gerekmez.
- Boşluk doldurup yanındaki elemanları iten görünmez yay: `spacer()`

## 3. Kontrol Akışı ve Yerel Durum (`if`, `each`, `state`)

Dil içinde karmaşık `let` değişkenleri, tip sistemi veya fonksiyon tanımları yoktur. Sadece ekranı doğrudan etkileyen hafif yapılar bulunur:

- **Yerel State:** Sadece görsel durumlar (açık/kapalı, seçili sekme) için `state isim: değer` kullanılır.
- **Koşul:** `if(koşul) { ... }` (isteğe bağlı `else { ... }`).
- **Döngü:** `each(liste) { ... }`.

## 4. Yerleşim (Layout) Modeli

- Akış elemanları (`row`, `col`, `grid`) içindeki çocukları otomatik hizalar.
- Üst üste binen veya serbest konumlu yapılar (pencere kontrol butonları, overlay, HUD) `stack` içinde `anchor` ve `offset` ile konumlandırılır.

## 5. Durumlar, Animasyon ve Shader

Ayrı bir stil dosyası (CSS gibi) yoktur. Her elemanın görsel halleri kendi bloğu içinde izole alt bloklar olarak yaşar:

```tess
button("Kaydet") {
    padding: (16, 8)
    radius: 8
    bg: theme.primary
    anim: spring(stiffness: 280, damping: 24)

    hover { bg: theme.primary_hover }
    press { scale: 0.96 }

    shader("glow.wgsl") {
        intensity: state.glow
        color: theme.accent
    }
}
```

## 6. Rust ↔ `.tess` İletişimi

İki taraf birbirine **Fine-grained Signal** (ince taneli reaktivite) mantığıyla bağlanır; tüm ekran yeniden çizilmez, sadece değişen özelliğe bağlı düğüm güncellenir.

- **Rust → UI (Veri):** Rust tarafındaki veri değiştiğinde (`has_update = true`), `.tess` içindeki ilgili `if` bloğu veya metin otomatik güncellenir.
- **UI → Rust (Olay):** `.tess` içinde closure (`=> { ... }`) yazılmaz. Sadece Rust'taki bir fonksiyon çağrılır (`on_click: app.update()`) veya yerel bir state değiştirilir (`on_click: open = !open`).
