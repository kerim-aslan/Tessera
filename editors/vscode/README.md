# Tessera UI (`.tess`) — VS Code & Antigravity Eklentisi

Sıfır `npm` bağımlılığı ile çalışan sözdizimi renklendirme (TextMate) + yerel Rust `tessera-lsp` dil sunucusu eklentisi.

## Özellikler
- **Sözdizimi Renklendirme**: Tüm Tessera bileşenleri, özellikler, `on_*` olayları, `theme.*` / `app.*` / `state.*` yolları, `#RRGGBB` renkler, `if`/`each`/`component`/`shader` blokları.
- **Canlı Hata & Uyarı (Diagnostics)**: `tessera-lang` parser ile anlık sözdizimi hataları, bilinmeyen bileşen ve `theme.*` token uyarıları.
- **Akıllı Otomatik Tamamlama**: Bileşen snippet'leri, özellikler, `theme.` sonrası tüm tema token'ları, `icon("...")` içi tüm yerleşik SDF ikonlar, `motion:`/`align:`/`variant:` enum değerleri.
- **Hover Dokümantasyonu**: Bileşen, özellik ve tema token'ları üzerine gelince açıklamalar.
- **Satır İçi Renk Seçici**: Tüm `#RRGGBB` / `#RRGGBBAA` renklerde tıklanabilir renk kutucuğu.
- **Outline & Go to Definition**: `window`, `component`, `state` anahattı ve `Ctrl+Tık` ile tanıma gitme.

## Kurulum
```powershell
cargo build --release -p tessera-lsp
# `editors/vscode` klasörünü VS Code ve Antigravity eklenti klasörlerine kopyalayın:
#   ~/.vscode/extensions/tessera-lang-0.2.0
#   ~/.antigravity/extensions/tessera-lang-0.2.0
```
Derlenen `tessera-lsp.exe` ikilisi eklenti içindeki `bin/` klasörüne yerleştirildiğinde her iki editörde ek ayar gerektirmeden otomatik çalışır.
