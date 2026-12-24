# Pin Shot untuk Windows

[English](README.md) · **Bahasa Indonesia**

Alat screenshot gratis dan open-source untuk Windows (ala CleanShot X / Snipaste). Tangkap area, jendela, atau layar penuh, beri anotasi, lalu tempel melayang di atas jendela lain, salin, atau simpan. Satu file `.exe` portable sekitar **230 KB**, tanpa installer, tanpa Electron, dibangun native dengan Rust dan Direct2D.

**[Download untuk Windows](https://github.com/muhakbarcom/pin-shot/releases/latest/download/pin-shot.exe)** · [Website](https://muhakbarcom.github.io/pin-shot/id/)

![Memberi anotasi pada screenshot dengan Pin Shot: kotak, pixelate, highlight, panah, teks, dan latar beautify](docs/demo.png)

## Fitur

- **Tiga mode tangkap**: area pilihan (`Alt + S`), jendela aktif (`Alt + Shift + W`), atau layar penuh (`Alt + Shift + F`). Di mode area, sekali klik langsung memilih jendela di bawah kursor.
- **Pin ke layar**: hasil tangkapan melayang di atas jendela lain. Geser untuk memindahkan, scroll untuk zoom, `Ctrl` + scroll untuk opacity, atau tarik sudut kanan bawah untuk mengubah ukuran.
- **Anotasi cepat**: panah, kotak, teks, highlight, dan pixelate, dengan lima warna, ukuran yang bisa diatur, undo, dan redo.
- **Pixelate untuk detail pribadi**: tiap blok diganti warna rata-ratanya di gambar yang disalin, disimpan, atau di-pin. Tutupi teks sepenuhnya, dan untuk password lebih aman dipotong dari gambar.
- **Beautify sekali klik**: sudut membulat, bayangan halus, dan empat latar gradient.
- **Salin atau simpan cepat**: disalin sebagai bitmap standar dan PNG, atau disimpan sebagai PNG bertanggal ke folder pilihan.
- **Sepenuhnya lokal**: tanpa koneksi jaringan, tanpa akun. **Start with Windows** opsional dan mati secara default.

## Instalasi

1. Unduh `pin-shot.exe` dari halaman Releases dan letakkan di folder tersendiri (misalnya `C:\Tools\PinShot\`).
2. Jalankan `pin-shot.exe`. Karena file belum memiliki sertifikat code-signing, Windows SmartScreen mungkin muncul: pilih **More info** → **Run anyway**.
3. Tekan **`Alt + S`**, atau klik ikon tray.

Kalau pintasan sudah dipakai aplikasi lain, Pin Shot memakai `Ctrl + Alt + S` / `W` / `F`. Menu tray menampilkan pintasan yang aktif.

## Pintasan

**Saat menangkap layar**

| Pintasan | Aksi |
| --- | --- |
| `V` `A` `R` `T` `H` `B` | Geser, Panah, Kotak, Teks, Highlight, Pixelate |
| `1` sampai `5` | Warna |
| Scroll mouse | Ukuran garis dan teks |
| `G` | Beautify: latar berikutnya, lalu mati |
| Tombol panah | Geser area 1 px (`Shift`: 10 px) |
| `Ctrl + Z` / `Ctrl + Y` | Undo / redo |
| `P` | Pin ke layar |
| `Enter`, `Ctrl + C`, atau klik ganda | Salin (klik ganda berlaku di alat Geser) |
| `Ctrl + S` | Simpan |
| `Esc` | Batal |

Saat mengetik teks, `Enter` untuk selesai dan `Shift + Enter` untuk baris baru.

**Di gambar yang di-pin**

| Pintasan | Aksi |
| --- | --- |
| Tarik | Pindahkan |
| Scroll mouse, `+` / `-` | Zoom (`0` untuk ukuran asli) |
| `Ctrl` + scroll mouse | Opacity |
| `Ctrl + C` / `Ctrl + S` | Salin / simpan |
| `Esc` atau klik ganda | Tutup |
| Klik kanan | Menu |

## Lokasi file

Screenshot disimpan di `Pictures\Pin Shot`. Untuk menggantinya, klik kanan ikon tray lalu pilih **Choose Save Folder...**; pilihan itu disimpan di `data/config.txt` di sebelah `pin-shot.exe`.

## Build dari source

Membutuhkan [Rust](https://rustup.rs) dengan toolchain Windows MSVC.

```powershell
cargo test
cargo build --release
```

Hasil binary berada di `target/release/pin-shot.exe`.

## Lisensi

[MIT](LICENSE)
