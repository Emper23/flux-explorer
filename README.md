# Flux Explorer

<p align="center">
  <img src="src-tauri/icons/flux-logo.png" alt="Flux Explorer logo" width="112">
</p>

**Less bloat. More flow.**

A lightweight Windows file explorer built with Rust and Tauri 2.

> Development preview (0.8.x). Back up important files before using file organization or duplicate removal. Performance measurements are limited to the documented local test workload; there is no general speed or memory guarantee.

[Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Changelog](CHANGELOG.md) · [Audit](AUDIT.md) · [Third-party inventory](THIRD_PARTY_NOTICES.md) · [Release checklist](RELEASE_CHECKLIST.md) · [Performance](PERFORMANCE.md)

Flux Explorer เป็นแอปจัดการไฟล์บน Windows ที่เขียนด้วย Rust และ Tauri v2 ใช้เปิดหลายโฟลเดอร์พร้อมกัน จัดหมวดหมู่ไฟล์ใน Downloads หรือค้นหาสำเนาที่มีเนื้อหาเหมือนกันก่อนย้ายลงถังขยะได้

## Download · ดาวน์โหลด

[![Download for Windows](https://img.shields.io/badge/Download-Windows%20x64-0078D4?style=for-the-badge&logo=windows&logoColor=white)](https://github.com/Emper23/flux-explorer/releases/download/v0.8.0/FluxExplorer-0.8.0-x64-setup.exe)
[![Standalone EXE](https://img.shields.io/badge/Standalone-EXE-333333?style=for-the-badge)](https://github.com/Emper23/flux-explorer/releases/download/v0.8.0/FluxExplorer.exe)

**Current preview: v0.8.0 — Windows x64**

| Download | Size | Usage |
| --- | ---: | --- |
| [Windows Installer (.exe)](https://github.com/Emper23/flux-explorer/releases/download/v0.8.0/FluxExplorer-0.8.0-x64-setup.exe) | 1.45 MiB | Install Flux Explorer |
| [Standalone executable (.exe)](https://github.com/Emper23/flux-explorer/releases/download/v0.8.0/FluxExplorer.exe) | 4.10 MiB | Run directly without installation |
| [Third-party notices](https://github.com/Emper23/flux-explorer/releases/download/v0.8.0/Third-party-notices.zip) | 798 KiB | Dependency licenses and notices |
| [SHA-256 checksums](https://github.com/Emper23/flux-explorer/releases/download/v0.8.0/SHA256SUMS.txt) | — | Verify downloaded files |

[All releases](https://github.com/Emper23/flux-explorer/releases) · [v0.8.0 release notes](https://github.com/Emper23/flux-explorer/releases/tag/v0.8.0) · [MIT license](LICENSE)

### Quick start

- Download the standalone EXE and open it, or download the installer to install the app.
- Windows x64 and Microsoft Edge WebView2 Runtime are required.
- No Rust, Node.js or build tools are required to use the prebuilt app.

> This is an unsigned development pre-release, not a stable release. Windows may display a SmartScreen warning. Installer integrity has been checked, but installation, upgrade and uninstallation have not been tested in a clean VM. Back up important files before using file organization or duplicate removal.

### วิธีเปิดใช้งาน

ดาวน์โหลด Installer หรือ Standalone EXE จากตารางด้านบน แล้วเปิดไฟล์บน Windows x64 ได้โดยไม่ต้องคอมไพล์ซอร์ส ต้องมี Microsoft Edge WebView2 Runtime ตัวโปรแกรมยังไม่ได้ลงลายเซ็นดิจิทัล และเป็นรุ่นทดลอง

สำหรับนักพัฒนา ดับเบิลคลิก [run-app.bat](run-app.bat) ในโฟลเดอร์โปรเจกต์ สคริปต์จะเปิดไฟล์ Release ที่มีอยู่ หรือเรียก Build หากยังไม่มีไฟล์โปรแกรม โดยต้องติดตั้ง Rust และ Tauri CLI ก่อน

## สร้างไฟล์จากเมนูคลิกขวา

1. เปิดโฟลเดอร์ปลายทาง ในมุมมองรายละเอียด ตารางไฟล์กว้าง 70% ของช่องรายการ พื้นที่ว่างทางขวาที่เหลือใช้คลิกขวาได้ แม้ในโฟลเดอร์ที่มีไฟล์เต็มหน้าจอ
2. คลิกขวาบนพื้นที่ว่าง แล้วชี้ที่เมนู **สร้าง ›** เลือกโฟลเดอร์, ทางลัด (`.lnk`), Bitmap image (`.bmp`), MQL5 Source File (`.mq5`), Text Document (`.txt`) หรือโฟลเดอร์ที่บีบอัด (`.zip`)
3. พิมพ์ชื่อแล้วกด Enter หากเลือกทางลัด ให้กรอกเส้นทางเต็มของไฟล์หรือโฟลเดอร์ที่ต้องการเปิดด้วย

คลิกซ้ายนอกเมนูเพื่อปิดทั้งเมนูหลักและเมนูย่อย ถ้าคลิกบนแถวไฟล์ แอปจะเลือกไฟล์นั้นให้ในคลิกเดียว

## เปิดโฟลเดอร์และค้นหา

หน้า Home แสดงไดรฟ์ พื้นที่ว่าง และโฟลเดอร์ที่ปักหมุด คลิกกลางที่โฟลเดอร์เพื่อเปิดในแท็บใหม่ หรือกด `Ctrl+L` เพื่อพิมพ์เส้นทาง เลือกไฟล์เพื่อดูรายละเอียด ตัวอย่างภาพหรือข้อความ และคัดลอกเส้นทางจากแผงด้านขวา

พิมพ์ชื่อในช่องค้นหาเพื่อกรองรายการในโฟลเดอร์ที่เปิดอยู่ กด Enter เมื่อต้องการค้นในโฟลเดอร์ย่อยด้วย

| งาน | ปุ่มลัด |
| --- | --- |
| เปิดแท็บใหม่ / ปิดแท็บปัจจุบัน | `Ctrl+T` / `Ctrl+W` |
| ตัด / คัดลอก / วางรายการผ่าน Windows Clipboard | `Ctrl+X` / `Ctrl+C` / `Ctrl+V` |
| เปลี่ยนชื่อรายการที่เลือก | `F2` |
| ย้ายรายการที่เลือกลงถังขยะ | `Delete` |

## Windows folder integration (0.8.1 development)

Available in the installed v0.8.1 build, not in the published v0.8.0 download. Open Settings → Windows integration → Set as default and confirm. This opt-in per-user registration handles normal filesystem folder and drive verbs where Windows honors them. To undo, select Restore Windows default before uninstalling or moving the installed application. The installer includes an uninstall restoration hook. Existing user-level defaults are not overwritten; virtual folders, UNC launch arguments, Win+E, and explicit calls to Windows Explorer are not guaranteed to open Flux. The Windows desktop shell and file-type associations are not replaced. Registry changes have been tested in disposable keys; live shell dispatch and actual install/uninstall still require verification.

## File operations (0.6.0)

- Settings ใช้ปุ่มแบ่งกลุ่มแทน Dropdown เดิม และสวิตช์ที่รองรับคีย์บอร์ด
- เมื่อ Copy/Cut/Paste หรือ Drag & Drop จะแสดงแผงงาน ชื่อไฟล์ ความคืบหน้า จำนวนรายการที่ดำเนินการ และความเร็วที่วัดได้ของไฟล์ปัจจุบัน
- กด Cancel เพื่อขอหยุดงาน การคัดลอกไฟล์ใช้ Windows CopyFileExW; การย้ายในไดรฟ์เดียวกันจะหยุดระหว่างรายการ
- File name conflicts ใน Settings เลือก Keep both (ตั้งชื่อใหม่) หรือ Skip ได้ ไม่มีการเขียนทับ
- รองรับครั้งละหนึ่ง batch ไม่ใช่คิวหลาย batch; รายการที่เสร็จแล้วไม่ถูกย้อนกลับ และอาจเหลือโฟลเดอร์ปลายทางที่คัดลอกไม่ครบ

## Native experience (0.5.0)

- กดปุ่ม Settings เพื่อเลือก Dark / Light / System, มุมมองไฟล์, ไฟล์ซ่อน และแถบรายละเอียด
- เปิด Restore tabs on startup เพื่อจำแท็บสูงสุด 32 แท็บในโปรไฟล์ WebView2 ของผู้ใช้ (ปิดเป็นค่าเริ่มต้น ไม่เก็บ UNC paths)
- กด Split view เพื่อเปิดโฟลเดอร์อีกด้าน แผงรองรองรับการนำทางและ Copy / Cut / Paste ผ่าน Windows Clipboard แต่ยังไม่มีฟีเจอร์ครบเหมือนแผงหลัก
- เปิด Windows title bar ใน Settings แล้วปิด–เปิดแอปใหม่ เพื่อใช้ปุ่มหน้าต่างมาตรฐานของระบบแทนแถบรวมกับแท็บ; การแสดง Snap Layout ขึ้นกับ Windows
- Native Clipboard รองรับรายการ CF_HDROP ของไฟล์และโฟลเดอร์ปกติ ไม่รองรับ virtual shell items หรือ OLE drag/drop completion notifications

## จัดหมวดหมู่และหาไฟล์ซ้ำ

กด **จัดหมวดหมู่** เพื่อดูว่าแต่ละไฟล์จะย้ายไปไหน เช่น ภาพเข้า `Images` และ PDF เข้า `Documents` ตรวจรายการแล้วกด **จัดระเบียบทันที** หากต้องการคืนไฟล์ ให้เปิดเมนูเดิมในโฟลเดอร์นั้นแล้วกด **ย้อนกลับ** ถ้าคืนได้เพียงบางไฟล์ กดซ้ำเพื่อลองเฉพาะรายการที่ค้างได้

สำหรับโฟลเดอร์ที่มีไฟล์เข้ามาบ่อย ให้เลือก **เฝ้าดูและจัดหมวดหมู่โฟลเดอร์นี้** แอปจะตรวจโฟลเดอร์เป็นระยะระหว่างที่เปิดอยู่ กด **หยุดเฝ้าดู** ในเมนูเดิมก่อนย้อนกลับหรือเปลี่ยนไปเฝ้าโฟลเดอร์อื่น

กด **หาไฟล์ซ้ำ** เพื่อสแกนโฟลเดอร์นี้รวมถึงโฟลเดอร์ย่อย แอปใช้ SHA-256 เปรียบเทียบเนื้อหาและเสนอให้เก็บไฟล์ที่มีเวลาแก้ไขเก่าสุดในแต่ละกลุ่ม ตรวจชื่อและตำแหน่งในผลสแกนก่อนกดย้ายสำเนาลงถังขยะ

## รันจากซอร์ส

โปรเจกต์ใช้ Rust stable สำหรับ Windows x64 (MSVC) ต้องมี WebView2 Runtime และ Visual Studio Build Tools (Desktop development with C++) หากต้องการสร้างตัวติดตั้งให้ติดตั้ง Tauri CLI 2.13.0 ด้วย เปิด PowerShell ที่โฟลเดอร์โปรเจกต์ แล้วรัน

```powershell
cd src-tauri
cargo run --locked
```

จากโฟลเดอร์ `src-tauri` เดียวกัน ใช้ `cargo test --locked` เพื่อรันชุดทดสอบ หรือ `cargo tauri build --bundles nsis --ci` เพื่อสร้าง `target\release\FluxExplorer.exe` และตัวติดตั้ง Windows

## Performance tests

Run `node tests/performance.cjs` at the project root. This test exercises real rendering code in a mocked DOM with 100 to 100,000 synthetic entries and measures HTML output, not WebView rendering, file I/O, RAM or FPS. Both grid sizes and the details view use viewport virtualization.

## ข้อจำกัดของรุ่นพัฒนา

- Cut ข้ามไดรฟ์ยังไม่รองรับ: ให้ Copy และตรวจความสมบูรณ์ก่อนลบต้นทางเอง
- Recursive Copy ไม่เดินตาม symbolic link หรือ directory junction และอาจเหลือโฟลเดอร์ปลายทางที่คัดลอกไม่ครบเมื่อเกิดข้อผิดพลาด
- ยังไม่ได้ยืนยันการติดตั้ง/ถอนการติดตั้ง และยังไม่มี benchmark หรือการรับรองความปลอดภัย
- ข้อมูล Quick Access, กฎจัดหมวดหมู่ และประวัติอยู่ในโฟลเดอร์ข้อมูลผู้ใช้เดิม ไม่ควรนำข้อมูลดังกล่าวขึ้น GitHub
- หากพบข้อความ Unresolved move ให้เก็บไฟล์ history.pending.json และตรวจสอบต้นทาง/ปลายทางก่อนดำเนินการต่อ ระบบจะไม่กู้คืนโดยเดาตำแหน่งไฟล์เอง
- Undo จะไม่ลบโฟลเดอร์หมวดหมู่ที่ว่างเปล่า เพื่อรักษาโฟลเดอร์เดิมของผู้ใช้
- ควรปิดโปรแกรมรุ่นเก่าก่อนเปิด 0.3.x เนื่องจากรุ่นเก่ายังไม่มี instance lock

## สัญญาอนุญาต

[MIT License](LICENSE)
