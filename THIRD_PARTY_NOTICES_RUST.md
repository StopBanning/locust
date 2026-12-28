# Third-party notices: the Rust libraries in the Mac app

Written by `apps/native/scripts/rust-notices.py`; do not edit it by hand. Run the script again when
`apps/native/Cargo.lock` changes. The copy inside the app holds every licence text in full, after this list,
under the name in brackets here (`text-...`).

Cargo.lock, without Locust's own entries: `9e5ad8ae2f65af7e2839e19487515348ca42289dd659b3181eb6db6762ea17c5`

The 465 libraries below are compiled into Locust for the Mac. Each licence is the one the library's
own manifest names, and each text is the one in its own source folder. Rust's standard library is compiled in
too. It is not one of cargo's packages, so it is not listed here: the notices it comes with are beside this list in
the app, in `COPYRIGHT-library.html`.

## No licence text in the library's folder (63)

These name their licence and carry no text of it.

- accesskit 0.25.2, MIT OR Apache-2.0
- accesskit_consumer 0.39.2, MIT OR Apache-2.0
- accesskit_macos 0.27.2, MIT OR Apache-2.0
- anymap3 1.1.0, BlueOak-1.0.0 OR MIT OR Apache-2.0; its COPYING only names the licence
- block2 0.5.1, MIT
- block2 0.6.2, MIT
- crc-catalog 2.5.0, MIT OR Apache-2.0
- dasp_sample 0.11.0, MIT OR Apache-2.0
- dispatch 0.2.0, MIT
- dispatch2 0.3.1, Zlib OR Apache-2.0 OR MIT
- ebml-iterable-specification 0.4.0, MIT
- is 0.12.1, MIT OR Apache-2.0
- nom-language 0.1.0, MIT
- objc-sys 0.3.5, MIT
- objc2 0.5.3, MIT
- objc2 0.6.5, MIT
- objc2-app-kit 0.2.2, MIT
- objc2-app-kit 0.3.2, Zlib OR Apache-2.0 OR MIT
- objc2-audio-toolbox 0.3.2, Zlib OR Apache-2.0 OR MIT
- objc2-av-foundation 0.3.2, Zlib OR Apache-2.0 OR MIT
- objc2-cloud-kit 0.3.2, Zlib OR Apache-2.0 OR MIT
- objc2-core-audio 0.3.2, Zlib OR Apache-2.0 OR MIT
- objc2-core-audio-types 0.3.2, Zlib OR Apache-2.0 OR MIT
- objc2-core-data 0.3.2, Zlib OR Apache-2.0 OR MIT
- objc2-core-foundation 0.3.2, Zlib OR Apache-2.0 OR MIT
- objc2-core-graphics 0.3.2, Zlib OR Apache-2.0 OR MIT
- objc2-core-image 0.3.2, Zlib OR Apache-2.0 OR MIT
- objc2-core-location 0.3.2, Zlib OR Apache-2.0 OR MIT
- objc2-core-media 0.3.2, Zlib OR Apache-2.0 OR MIT
- objc2-core-text 0.3.2, Zlib OR Apache-2.0 OR MIT
- objc2-core-video 0.3.2, Zlib OR Apache-2.0 OR MIT
- objc2-encode 4.1.0, MIT
- objc2-foundation 0.2.2, MIT
- objc2-foundation 0.3.2, MIT
- objc2-io-surface 0.3.2, Zlib OR Apache-2.0 OR MIT
- objc2-javascript-core 0.3.2, Zlib OR Apache-2.0 OR MIT
- objc2-metal 0.3.2, Zlib OR Apache-2.0 OR MIT
- objc2-pdf-kit 0.3.2, Zlib OR Apache-2.0 OR MIT
- objc2-quartz-core 0.3.2, Zlib OR Apache-2.0 OR MIT
- objc2-security 0.3.2, Zlib OR Apache-2.0 OR MIT
- objc2-user-notifications 0.3.2, Zlib OR Apache-2.0 OR MIT
- objc2-web-kit 0.3.2, Zlib OR Apache-2.0 OR MIT
- profiling 1.0.18, MIT OR Apache-2.0
- ratex-font 0.1.15, MIT
- ratex-font-loader 0.1.15, MIT
- ratex-katex-fonts 0.1.15, MIT; its folder holds only fonts/FONT_NOTICE.txt, fonts/OFL.txt, for a part of it
- ratex-layout 0.1.15, MIT
- ratex-lexer 0.1.15, MIT
- ratex-parser 0.1.15, MIT
- ratex-render 0.1.15, MIT
- ratex-types 0.1.15, MIT
- ratex-unicode-font 0.1.15, MIT
- sonora-aec3 0.3.0, BSD-3-Clause
- str0m-proto 0.8.0, MIT OR Apache-2.0
- symphonia 0.5.5, MPL-2.0
- symphonia-codec-vorbis 0.5.5, MPL-2.0
- symphonia-core 0.5.5, MPL-2.0
- symphonia-format-mkv 0.5.5, MPL-2.0
- symphonia-format-ogg 0.5.5, MPL-2.0
- symphonia-metadata 0.5.5, MPL-2.0
- symphonia-utils-xiph 0.5.5, MPL-2.0
- taffy 0.15.1, MIT
- tract-extra 0.23.12, MIT OR Apache-2.0

## Not a permissive licence, or not known (8)

The Mozilla Public License 2.0 (MPL-2.0) asks that whoever gets the app is told how to get the source of the files
under it. Each address is of the exact version compiled in, as an archive (.tar.gz).

- opuscule 0.2.2, MPL-2.0. Locust uses it as published, unchanged, and its source is at https://static.crates.io/crates/opuscule/0.2.2/download
- symphonia 0.5.5, MPL-2.0. Locust uses it as published, unchanged, and its source is at https://static.crates.io/crates/symphonia/0.5.5/download
- symphonia-codec-vorbis 0.5.5, MPL-2.0. Locust uses it as published, unchanged, and its source is at https://static.crates.io/crates/symphonia-codec-vorbis/0.5.5/download
- symphonia-core 0.5.5, MPL-2.0. Locust uses it as published, unchanged, and its source is at https://static.crates.io/crates/symphonia-core/0.5.5/download
- symphonia-format-mkv 0.5.5, MPL-2.0. Locust uses it as published, unchanged, and its source is at https://static.crates.io/crates/symphonia-format-mkv/0.5.5/download
- symphonia-format-ogg 0.5.5, MPL-2.0. Locust uses it as published, unchanged, and its source is at https://static.crates.io/crates/symphonia-format-ogg/0.5.5/download
- symphonia-metadata 0.5.5, MPL-2.0. Locust uses it as published, unchanged, and its source is at https://static.crates.io/crates/symphonia-metadata/0.5.5/download
- symphonia-utils-xiph 0.5.5, MPL-2.0. Locust uses it as published, unchanged, and its source is at https://static.crates.io/crates/symphonia-utils-xiph/0.5.5/download

## Libraries

| Library | Version | Licence | Texts |
|---|---|---|---|
| [ab_glyph](https://github.com/alexheretic/ab-glyph) | 0.2.32 | Apache-2.0 | LICENSE (text-59d8f0ba87) |
| [ab_glyph_rasterizer](https://github.com/alexheretic/ab-glyph) | 0.1.10 | Apache-2.0 | LICENSE (text-59d8f0ba87) |
| [accesskit](https://github.com/AccessKit/accesskit) | 0.25.2 | MIT OR Apache-2.0 | none |
| [accesskit_consumer](https://github.com/AccessKit/accesskit) | 0.39.2 | MIT OR Apache-2.0 | none |
| [accesskit_macos](https://github.com/AccessKit/accesskit) | 0.27.2 | MIT OR Apache-2.0 | none |
| [adler2](https://github.com/oyvindln/adler2) | 2.0.1 | 0BSD OR MIT OR Apache-2.0 | LICENSE-0BSD (text-4bfb0fc737), LICENSE-APACHE (text-43e57b1f30), LICENSE-MIT (text-fe2a981798) |
| [aead](https://github.com/RustCrypto/traits) | 0.5.2 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-9bd2b7d853) |
| [aead](https://github.com/RustCrypto/traits) | 0.6.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-d7d8d90ece) |
| [aes](https://github.com/RustCrypto/block-ciphers) | 0.8.4 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-830fe570a3) |
| [aes](https://github.com/RustCrypto/block-ciphers) | 0.9.4 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-13baf4b02a) |
| [aes-gcm](https://github.com/RustCrypto/AEADs) | 0.10.3 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-6d943faf74) |
| [aes-gcm](https://github.com/RustCrypto/AEADs) | 0.11.1 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-ef7820cdb3) |
| [aho-corasick](https://github.com/BurntSushi/aho-corasick) | 1.1.5 | Unlicense OR MIT | COPYING (text-7e7a2c785f), LICENSE-MIT (text-952115fb93), UNLICENSE (text-2069c208cb) |
| [anyhow](https://github.com/dtolnay/anyhow) | 1.0.104 | MIT OR Apache-2.0 | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-fe2a981798) |
| [anymap3](https://github.com/reivilibre/anymap3) | 1.1.0 | BlueOak-1.0.0 OR MIT OR Apache-2.0 | COPYING (text-141287a865) |
| [arboard](https://github.com/1Password/arboard) | 3.7.0 | MIT OR Apache-2.0 | LICENSE-APACHE.txt (text-59d8f0ba87), LICENSE-MIT.txt (text-aaf7d597ec) |
| [arrayref](https://github.com/droundy/arrayref) | 0.3.9 | BSD-2-Clause | LICENSE (text-c90a7bc419) |
| [arrayvec](https://github.com/bluss/arrayvec) | 0.7.8 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-625eb06245) |
| [atoi_simd](https://github.com/RoDmitry/atoi_simd) | 0.18.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-598b3e7166), LICENSE-MIT (text-4825b76462) |
| [audio-codec-algorithms](https://github.com/karip/audio-codec-algorithms) | 0.8.1 | 0BSD OR Apache-2.0 | LICENSE-0BSD (text-97d931571a), LICENSE-APACHE (text-59d8f0ba87) |
| [audioadapter](https://github.com/HEnquist/audioadapter-rs) | 5.0.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-de391f6868), LICENSE.txt (text-415d50d03e) |
| [audioadapter-buffers](https://github.com/HEnquist/audioadapter-buffers-rs) | 5.2.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-de391f6868), LICENSE.txt (text-415d50d03e) |
| [audioadapter-sample](https://github.com/HEnquist/audioadapter-sample-rs) | 5.2.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-de391f6868), LICENSE.txt (text-415d50d03e) |
| [base16ct](https://github.com/RustCrypto/formats/tree/master/base16ct) | 0.2.0 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-5dc1d6e679) |
| [base16ct](https://github.com/RustCrypto/formats) | 1.0.0 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-26b38580fd) |
| [base64](https://github.com/marshallpierce/rust-base64) | 0.22.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-8022d7ab74) |
| [base64ct](https://github.com/RustCrypto/formats) | 1.8.3 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-b6085e57ba) |
| [bit-set](https://github.com/contain-rs/bit-set) | 0.10.0 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-71bc93e835) |
| [bit-set](https://github.com/contain-rs/bit-vec) | 0.11.1 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-5376f07638) |
| [bit-set](https://github.com/contain-rs/bit-set) | 0.8.0 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-5376f07638) |
| [bit-vec](https://github.com/contain-rs/bit-vec) | 0.10.2 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-5376f07638) |
| [bit-vec](https://github.com/contain-rs/bit-vec) | 0.8.0 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-5376f07638) |
| [bit-vec](https://github.com/contain-rs/bit-vec) | 0.9.1 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-5376f07638) |
| [bitflags](https://github.com/bitflags/bitflags) | 1.3.2 | MIT/Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-c25311c4c6) |
| [bitflags](https://github.com/bitflags/bitflags) | 2.13.2 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-c25311c4c6) |
| [blake3](https://github.com/BLAKE3-team/BLAKE3) | 1.8.7 | CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception | LICENSE_A2 (text-6e9ccad97c), LICENSE_A2LLVM (text-acc2f6e6b4), LICENSE_CC0 (text-05d9f1a0af) |
| [block-buffer](https://github.com/RustCrypto/utils) | 0.10.4 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-5df37ed67c) |
| [block-buffer](https://github.com/RustCrypto/utils) | 0.12.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-7a4ef85ca0) |
| [block2](https://github.com/madsmtm/objc2) | 0.5.1 | MIT | none |
| [block2](https://github.com/madsmtm/objc2) | 0.6.2 | MIT | none |
| [bumpalo](https://github.com/fitzgen/bumpalo) | 3.20.3 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-d36be0aa3b) |
| [bytemuck](https://github.com/Lokathor/bytemuck) | 1.25.2 | Zlib OR Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-bbb0c7a72c), LICENSE-ZLIB (text-7ab00508d3) |
| [byteorder](https://github.com/BurntSushi/byteorder) | 1.5.0 | Unlicense OR MIT | COPYING (text-7e7a2c785f), LICENSE-MIT (text-952115fb93), UNLICENSE (text-2069c208cb) |
| [byteorder-lite](https://github.com/image-rs/byteorder-lite) | 0.1.0 | Unlicense OR MIT | LICENSE-MIT (text-952115fb93), UNLICENSE (text-2069c208cb) |
| [bytes](https://github.com/tokio-rs/bytes) | 1.12.1 | MIT | LICENSE (text-0893c838a4) |
| [calamine](https://github.com/tafia/calamine) | 0.38.0 | MIT | LICENSE-MIT.md (text-5e15bebf0f) |
| [ccm](https://github.com/RustCrypto/AEADs) | 0.6.1 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-192e528aae) |
| [cfg-if](https://github.com/rust-lang/cfg-if) | 1.0.5 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-6bf6d79db7) |
| [chacha20](https://github.com/RustCrypto/stream-ciphers) | 0.10.2 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-ef7820cdb3) |
| [chacha20poly1305](https://github.com/RustCrypto/AEADs) | 0.11.0 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-ef7820cdb3) |
| [chrono](https://github.com/chronotope/chrono) | 0.4.45 | MIT OR Apache-2.0 | LICENSE.txt (text-737f471130) |
| [cipher](https://github.com/RustCrypto/traits) | 0.4.4 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-5c0a0d219b) |
| [cipher](https://github.com/RustCrypto/traits) | 0.5.3 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-54383a78e9) |
| [cmov](https://github.com/RustCrypto/utils) | 0.5.4 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-11347be29e) |
| [codepage](https://github.com/hsivonen/codepage) | 0.1.3 | Apache-2.0 OR MIT | COPYRIGHT (text-4e2e412dfc), LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-69fb5adae1) |
| [codespan-reporting](https://github.com/brendanzab/codespan) | 0.13.1 | Apache-2.0 | LICENSE (text-0ffddef9e4) |
| [combine](https://github.com/Marwes/combine) | 4.6.9 | MIT | LICENSE (text-cfabb16414) |
| [const-oid](https://github.com/RustCrypto/formats) | 0.10.3 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-192e528aae) |
| [const-oid](https://github.com/RustCrypto/formats/tree/master/const-oid) | 0.9.6 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-9d6388cb7a) |
| [constant_time_eq](https://github.com/cesarb/constant_time_eq) | 0.4.2 | CC0-1.0 OR MIT-0 OR Apache-2.0 | LICENSE-APACHE (text-59d8f0ba87), LICENSE-CC0 (text-05d9f1a0af), LICENSE-MIT0 (text-6c0fe40010) |
| [constant_time_eq](https://codeberg.org/cesarb/constant_time_eq) | 0.6.1 | CC0-1.0 OR MIT-0 OR Apache-2.0 | LICENSE-APACHE (text-59d8f0ba87), LICENSE-CC0 (text-05d9f1a0af), LICENSE-MIT0 (text-6c0fe40010) |
| [core-foundation](https://github.com/servo/core-foundation-rs) | 0.9.4 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-f68b2461e0) |
| [core-foundation-sys](https://github.com/servo/core-foundation-rs) | 0.8.7 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-f68b2461e0) |
| [core-graphics](https://github.com/servo/core-foundation-rs) | 0.23.2 | MIT OR Apache-2.0 | COPYRIGHT (text-9fba058782), LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-f68b2461e0) |
| [core-graphics-types](https://github.com/servo/core-foundation-rs) | 0.1.3 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-f68b2461e0) |
| [core_detect](https://github.com/thomcc/core_detect) (Intel only) | 1.0.0 | MIT/Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-705524a2bf) |
| [core_maths](https://github.com/robertbastian/core_maths) | 0.1.1 | MIT | LICENSE (text-ee47ab7d44) |
| [coreaudio-rs](https://github.com/RustAudio/coreaudio-rs.git) | 0.14.2 | MIT/Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-f6b06eca85) |
| [cpal](https://github.com/RustAudio/cpal) | 0.18.2 | Apache-2.0 | LICENSE (text-0ffddef9e4) |
| [cpubits](https://github.com/RustCrypto/utils) | 0.1.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-ed7f0cddb0) |
| [cpufeatures](https://github.com/RustCrypto/utils) | 0.2.17 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-516c5a27fb) |
| [cpufeatures](https://github.com/RustCrypto/utils) | 0.3.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-192e528aae) |
| [crc](https://github.com/mrhooray/crc-rs.git) | 3.4.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-23ae092397), LICENSE-MIT (text-3683bd464d) |
| [crc-catalog](https://github.com/akhilles/crc-catalog.git) | 2.5.0 | MIT OR Apache-2.0 | none |
| [crc32fast](https://github.com/srijs/rust-crc32fast) | 1.5.4 | MIT OR Apache-2.0 | LICENSE-APACHE (text-958e28cd3f), LICENSE-MIT (text-05c28b49ee) |
| [crypto-bigint](https://github.com/RustCrypto/crypto-bigint) | 0.5.5 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-d767610cde) |
| [crypto-bigint](https://github.com/RustCrypto/crypto-bigint) | 0.7.12 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-84d7eea562) |
| [crypto-common](https://github.com/RustCrypto/traits) | 0.1.7 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-6e40c7393f) |
| [crypto-common](https://github.com/RustCrypto/traits) | 0.2.2 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-3842af121d) |
| [ctr](https://github.com/RustCrypto/block-modes) | 0.10.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-d80d000f89) |
| [ctr](https://github.com/RustCrypto/block-modes) | 0.9.2 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-d80d000f89) |
| [ctrlc](https://github.com/Detegr/rust-ctrlc.git) | 3.5.2 | MIT/Apache-2.0 | LICENSE-APACHE (text-aef76439d8), LICENSE-MIT (text-fe2a981798) |
| [ctutils](https://github.com/RustCrypto/utils) | 0.4.9 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-71f39e4743) |
| [cursor-icon](https://github.com/rust-windowing/cursor-icon) | 1.2.0 | MIT OR Apache-2.0 OR Zlib | LICENSE-APACHE (text-fd3d2c9b73), LICENSE-MIT (text-db5f6bc4dd), LICENSE-ZLIB (text-7c0e9d615a) |
| [curve25519-dalek](https://github.com/dalek-cryptography/curve25519-dalek/tree/main/curve25519-dalek) | 4.1.3 | BSD-3-Clause | LICENSE (text-f5e6b33c83) |
| [curve25519-dalek](https://github.com/dalek-cryptography/curve25519-dalek/tree/main/curve25519-dalek) | 5.1.0 | BSD-3-Clause | LICENSE (text-b3e9fd8bf7) |
| [dasp_sample](https://github.com/rustaudio/sample.git) | 0.11.0 | MIT OR Apache-2.0 | none |
| [data-url](https://github.com/servo/rust-url) | 0.3.2 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-754203e3cf) |
| [debug_unsafe](https://github.com/RoDmitry/debug_unsafe) | 0.1.4 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0c44fc4814), LICENSE-MIT (text-61b198b620) |
| [der](https://github.com/RustCrypto/formats/tree/master/der) | 0.7.10 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-234f734834) |
| [der](https://github.com/RustCrypto/formats) | 0.8.3 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-192e528aae) |
| [deranged](https://github.com/jhpratt/deranged) | 0.5.9 | MIT OR Apache-2.0 | LICENSE-Apache (text-8b496867ab), LICENSE-MIT (text-b99d57e191) |
| [derive_more](https://github.com/JelteF/derive_more) | 2.1.1 | MIT | LICENSE (text-2da22a1865) |
| [digest](https://github.com/RustCrypto/traits) | 0.10.7 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-c84ea1490b) |
| [digest](https://github.com/RustCrypto/traits) | 0.11.3 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-96dd5b9548) |
| [dimpl](https://github.com/algesten/dimpl) | 0.9.0 | MIT OR Apache-2.0 | LICENSE-APACHE.txt (text-0ffddef9e4), LICENSE-MIT.txt (text-a243a22ce7) |
| [dispatch](http://github.com/SSheldon/rust-dispatch) | 0.2.0 | MIT | none |
| [dispatch2](https://github.com/madsmtm/objc2) | 0.3.1 | Zlib OR Apache-2.0 OR MIT | none |
| [downcast-rs](https://github.com/marcianx/downcast-rs) | 1.2.1 | MIT/Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-43c95b6c8b) |
| [downcast-rs](https://github.com/marcianx/downcast-rs) | 2.0.2 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-43c95b6c8b) |
| [dpi](https://github.com/rust-windowing/winit) | 0.1.2 | Apache-2.0 AND MIT | LICENSE (text-958e28cd3f), LICENSE-LIBM-MIT (text-4185c7e32a) |
| [dyn-clone](https://github.com/dtolnay/dyn-clone) | 1.0.20 | MIT OR Apache-2.0 | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-fe2a981798) |
| [dyn-hash](https://github.com/dtolnay/dyn-hash) | 1.0.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-fe2a981798) |
| [ebml-iterable](https://github.com/austinleroy/ebml-iterable) | 0.7.1 | MIT | LICENSE (text-2d300d93e5) |
| [ebml-iterable-specification](https://github.com/austinleroy/ebml-iterable) | 0.4.0 | MIT | none |
| [ecdsa](https://github.com/RustCrypto/signatures) | 0.17.1 | Apache-2.0 OR MIT | LICENSE-APACHE (text-6d72a88e60), LICENSE-MIT (text-c265144174) |
| [either](https://github.com/rayon-rs/either) | 1.19.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-f6b06eca85) |
| [elliptic-curve](https://github.com/RustCrypto/traits/tree/master/elliptic-curve) | 0.13.8 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-c4e54b3a84) |
| [elliptic-curve](https://github.com/RustCrypto/traits) | 0.14.3 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-aa08447b29) |
| [encoding_rs](https://github.com/hsivonen/encoding_rs) | 0.8.44 | (Apache-2.0 OR MIT) AND BSD-3-Clause | COPYRIGHT (text-96ddb586b5), LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-69fb5adae1), LICENSE-WHATWG (text-4ad2597de7) |
| [equivalent](https://github.com/indexmap-rs/equivalent) | 1.0.3 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-3c7d8bcc6f) |
| [erased-serde](https://github.com/dtolnay/erased-serde) | 0.4.12 | MIT OR Apache-2.0 | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-fe2a981798) |
| [errno](https://github.com/lambda-fairy/rust-errno) | 0.3.14 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-721c9cd49f) |
| [fancy-regex](https://github.com/fancy-regex/fancy-regex) | 0.14.0 | MIT | LICENSE (text-c03a8cfc7d) |
| [fast-float2](https://github.com/Alexhuszagh/fast-float-rust) | 0.2.4 | MIT OR Apache-2.0 | LICENSE-APACHE (text-40b094f73b), LICENSE-MIT (text-fe2a981798) |
| [fastrand](https://github.com/smol-rs/fastrand) | 2.5.0 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-fe2a981798) |
| [fdeflate](https://github.com/image-rs/fdeflate) | 0.3.7 | MIT OR Apache-2.0 | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-7c9b48b52d) |
| [ff](https://github.com/zkcrypto/ff) | 0.13.1 | MIT/Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-19e1eb58e4) |
| [ff](https://github.com/zkcrypto/ff) | 0.14.0 | MIT/Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-19e1eb58e4) |
| [filedescriptor](https://github.com/wezterm/wezterm) | 0.8.3 | MIT | LICENSE.md (text-2f6dd05215) |
| [filetime](https://github.com/alexcrichton/filetime) | 0.2.30 | MIT/Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-6bf6d79db7) |
| [flagset](https://github.com/enarx/flagset) | 0.4.7 | Apache-2.0 | LICENSE (text-0ffddef9e4) |
| [flate2](https://github.com/rust-lang/flate2-rs) | 1.1.11 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-697ea72a94) |
| [float-cmp](https://github.com/mikedilger/float-cmp) | 0.9.0 | MIT | LICENSE (text-7cde3795b0) |
| [foldhash](https://github.com/orlp/foldhash) | 0.2.0 | Zlib | LICENSE (text-3a31f72fe7) |
| [font-types](https://github.com/googlefonts/fontations) | 0.12.7 | MIT OR Apache-2.0 | LICENSE-APACHE (text-105b5c924c), LICENSE-MIT (text-ba498e49a7) |
| [fontdb](https://github.com/RazrFalcon/fontdb) | 0.23.0 | MIT | LICENSE (text-42fce1812d) |
| [fontique](https://github.com/linebender/parley) | 0.12.0 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-1a6580dd9d) |
| [foreign-types](https://github.com/sfackler/foreign-types) | 0.5.0 | MIT/Apache-2.0 | LICENSE-APACHE (text-958e28cd3f), LICENSE-MIT (text-cbfccc2f8c) |
| [foreign-types-shared](https://github.com/sfackler/foreign-types) | 0.3.1 | MIT/Apache-2.0 | LICENSE-APACHE (text-958e28cd3f), LICENSE-MIT (text-cbfccc2f8c) |
| [form_urlencoded](https://github.com/servo/rust-url) | 1.2.2 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-a468c24740) |
| [futures](https://github.com/rust-lang/futures-rs) | 0.3.34 | MIT OR Apache-2.0 | LICENSE-APACHE (text-52b86d7cac), LICENSE-MIT (text-be1847dc49) |
| [futures-channel](https://github.com/rust-lang/futures-rs) | 0.3.34 | MIT OR Apache-2.0 | LICENSE-APACHE (text-52b86d7cac), LICENSE-MIT (text-be1847dc49) |
| [futures-core](https://github.com/rust-lang/futures-rs) | 0.3.34 | MIT OR Apache-2.0 | LICENSE-APACHE (text-52b86d7cac), LICENSE-MIT (text-be1847dc49) |
| [futures-executor](https://github.com/rust-lang/futures-rs) | 0.3.34 | MIT OR Apache-2.0 | LICENSE-APACHE (text-52b86d7cac), LICENSE-MIT (text-be1847dc49) |
| [futures-io](https://github.com/rust-lang/futures-rs) | 0.3.34 | MIT OR Apache-2.0 | LICENSE-APACHE (text-52b86d7cac), LICENSE-MIT (text-be1847dc49) |
| [futures-sink](https://github.com/rust-lang/futures-rs) | 0.3.34 | MIT OR Apache-2.0 | LICENSE-APACHE (text-52b86d7cac), LICENSE-MIT (text-be1847dc49) |
| [futures-task](https://github.com/rust-lang/futures-rs) | 0.3.34 | MIT OR Apache-2.0 | LICENSE-APACHE (text-52b86d7cac), LICENSE-MIT (text-be1847dc49) |
| [futures-util](https://github.com/rust-lang/futures-rs) | 0.3.34 | MIT OR Apache-2.0 | LICENSE-APACHE (text-52b86d7cac), LICENSE-MIT (text-be1847dc49) |
| [generic-array](https://github.com/fizyk20/generic-array.git) | 0.14.7 | MIT | LICENSE (text-2f1ac69818) |
| [getrandom](https://github.com/rust-random/getrandom) | 0.2.17 | MIT OR Apache-2.0 | LICENSE-APACHE (text-a0b9af0d16), LICENSE-MIT (text-84bde97c22) |
| [getrandom](https://github.com/rust-random/getrandom) | 0.3.4 | MIT OR Apache-2.0 | LICENSE-APACHE (text-a0b9af0d16), LICENSE-MIT (text-1e13a8a06f) |
| [getrandom](https://github.com/rust-random/getrandom) | 0.4.3 | MIT OR Apache-2.0 | LICENSE-APACHE (text-a0b9af0d16), LICENSE-MIT (text-cb140e49d1) |
| [ghash](https://github.com/RustCrypto/universal-hashes) | 0.5.1 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-fa9599d23d) |
| [ghash](https://github.com/RustCrypto/universal-hashes) | 0.6.0 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-ef7820cdb3) |
| [group](https://github.com/zkcrypto/group) | 0.13.0 | MIT/Apache-2.0 | COPYRIGHT (text-6980dcf02c), LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-fe2a981798) |
| [group](https://github.com/zkcrypto/group) | 0.14.0 | MIT/Apache-2.0 | COPYRIGHT (text-6980dcf02c), LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-fe2a981798) |
| [half](https://github.com/VoidStarKat/half-rs) | 2.7.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-7c9b48b52d) |
| [harfrust](https://github.com/harfbuzz/harfrust) | 0.12.0 | MIT | LICENSE (text-c17f624547) |
| [hashbrown](https://github.com/rust-lang/hashbrown) | 0.16.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-7e1f7cb813) |
| [hashbrown](https://github.com/rust-lang/hashbrown) | 0.17.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-7e1f7cb813) |
| [hkdf](https://github.com/RustCrypto/KDFs/) | 0.12.4 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-f1c7fcb19b) |
| [hkdf](https://github.com/RustCrypto/KDFs/) | 0.13.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-f1c7fcb19b) |
| [hmac](https://github.com/RustCrypto/MACs) | 0.12.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-c84ea1490b) |
| [hmac](https://github.com/RustCrypto/MACs) | 0.13.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-c84ea1490b) |
| [hybrid-array](https://github.com/RustCrypto/hybrid-array) | 0.4.15 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-11347be29e) |
| [iana-time-zone](https://github.com/strawlab/iana-time-zone) | 0.1.65 | MIT OR Apache-2.0 | LICENSE-APACHE (text-52f0281d4f), LICENSE-MIT (text-45edca3923) |
| [icu_collections](https://github.com/unicode-org/icu4x) | 2.4.0 | Unicode-3.0 | LICENSE (text-96fb22b42a) |
| [icu_locale_core](https://github.com/unicode-org/icu4x) | 2.4.0 | Unicode-3.0 | LICENSE (text-96fb22b42a) |
| [icu_locale_fallback](https://github.com/unicode-org/icu4x) | 2.4.0 | Unicode-3.0 | LICENSE (text-96fb22b42a) |
| [icu_locale_fallback_data](https://github.com/unicode-org/icu4x) | 2.4.0 | Unicode-3.0 | LICENSE (text-96fb22b42a) |
| [icu_normalizer](https://github.com/unicode-org/icu4x) | 2.4.0 | Unicode-3.0 | LICENSE (text-96fb22b42a) |
| [icu_normalizer_data](https://github.com/unicode-org/icu4x) | 2.4.0 | Unicode-3.0 | LICENSE (text-96fb22b42a) |
| [icu_properties](https://github.com/unicode-org/icu4x) | 2.4.0 | Unicode-3.0 | LICENSE (text-96fb22b42a) |
| [icu_properties_data](https://github.com/unicode-org/icu4x) | 2.4.0 | Unicode-3.0 | LICENSE (text-96fb22b42a) |
| [icu_provider](https://github.com/unicode-org/icu4x) | 2.4.0 | Unicode-3.0 | LICENSE (text-96fb22b42a) |
| [icu_segmenter](https://github.com/unicode-org/icu4x) | 2.4.0 | Unicode-3.0 | LICENSE (text-96fb22b42a) |
| [icu_segmenter_data](https://github.com/unicode-org/icu4x) | 2.4.0 | Unicode-3.0 | LICENSE (text-96fb22b42a) |
| [idna](https://github.com/servo/rust-url/) | 1.1.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-754203e3cf) |
| [idna_adapter](https://github.com/hsivonen/idna_adapter) | 1.2.2 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-167e2f3680) |
| [image](https://github.com/image-rs/image) | 0.25.10 | MIT OR Apache-2.0 | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-7c9b48b52d) |
| [image-webp](https://github.com/image-rs/image-webp) | 0.2.4 | MIT OR Apache-2.0 | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-7c9b48b52d) |
| [imagesize](https://github.com/Roughsketch/imagesize) | 0.13.0 | MIT | LICENSE (text-acb6d6b1ed) |
| [indexmap](https://github.com/indexmap-rs/indexmap) | 2.14.2 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-72c966073e) |
| [inout](https://github.com/RustCrypto/utils) | 0.1.4 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-4996ef8123) |
| [inout](https://github.com/RustCrypto/utils) | 0.2.6 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-76267e2333) |
| [inventory](https://github.com/dtolnay/inventory) | 0.3.27 | MIT OR Apache-2.0 | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-fe2a981798) |
| [is](https://github.com/algesten/str0m) | 0.12.1 | MIT OR Apache-2.0 | none |
| [itertools](https://github.com/rust-itertools/itertools) | 0.15.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-f6b06eca85) |
| [itoa](https://github.com/dtolnay/itoa) | 1.0.18 | MIT OR Apache-2.0 | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-fe2a981798) |
| [kurbo](https://github.com/linebender/kurbo) | 0.11.3 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-2282235099) |
| [lazy_static](https://github.com/rust-lang-nursery/lazy-static.rs) | 1.5.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-fe2a981798) |
| [libc](https://github.com/rust-lang/libc) | 0.2.191 | MIT OR Apache-2.0 | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-6ebd8d40ce) |
| [libloading](https://github.com/nagisa/rust_libloading/) | 0.8.9 | ISC | LICENSE (text-121aea2578) |
| [libm](https://github.com/rust-lang/compiler-builtins) | 0.2.16 | MIT | LICENSE.txt (text-34dc73ea39) |
| [linebender_resource_handle](https://github.com/linebender/raw_resource_handle) | 0.1.1 | Apache-2.0 OR MIT | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-7c9b48b52d) |
| [litemap](https://github.com/unicode-org/icu4x) | 0.8.3 | Unicode-3.0 | LICENSE (text-96fb22b42a) |
| [lock_api](https://github.com/Amanieu/parking_lot) | 0.4.14 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-2810737fc5) |
| [log](https://github.com/rust-lang/log) | 0.4.35 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-c25311c4c6) |
| [mach2](https://github.com/JohnTitor/mach2) | 0.6.0 | BSD-2-Clause OR MIT OR Apache-2.0 | LICENSE-APACHE (text-59d8f0ba87), LICENSE-BSD (text-ccceadf16e), LICENSE-MIT (text-05769fb4d2) |
| [maplit](https://github.com/bluss/maplit) | 1.0.2 | MIT/Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-f6b06eca85) |
| [matrixmultiply](https://github.com/bluss/matrixmultiply/) | 0.3.11 | MIT/Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-f7539d1070) |
| [memchr](https://github.com/BurntSushi/memchr) | 2.8.3 | Unlicense OR MIT | COPYING (text-7e7a2c785f), LICENSE-MIT (text-952115fb93), UNLICENSE (text-2069c208cb) |
| [memmap2](https://github.com/RazrFalcon/memmap2-rs) | 0.9.12 | MIT OR Apache-2.0 | LICENSE-APACHE (text-c7b80bdde4), LICENSE-MIT (text-8b7b00e749) |
| [metrics](https://github.com/metrics-rs/metrics) | 0.24.6 | MIT | LICENSE (text-251d10d09f) |
| [miniz_oxide](https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide) | 0.8.9 | MIT OR Zlib OR Apache-2.0 | LICENSE (text-9a3c7889be), LICENSE-APACHE.md (text-59d8f0ba87), LICENSE-MIT.md (text-9a3c7889be), LICENSE-ZLIB.md (text-f6f0628213) |
| [miniz_oxide](https://github.com/Frommi/miniz_oxide/tree/master/miniz_oxide) | 0.9.1 | MIT OR Zlib OR Apache-2.0 | LICENSE (text-9a3c7889be), LICENSE-APACHE.md (text-59d8f0ba87), LICENSE-MIT.md (text-9a3c7889be), LICENSE-ZLIB.md (text-f6f0628213) |
| [mio](https://github.com/tokio-rs/mio) | 1.2.4 | MIT | LICENSE (text-047b433bb0) |
| [moxcms](https://github.com/awxkee/moxcms.git) | 0.8.1 | BSD-3-Clause OR Apache-2.0 | LICENSE-APACHE.md (text-642fcbed26), LICENSE.md (text-93d059f39a) |
| [naga](https://github.com/gfx-rs/wgpu) | 30.0.1 | MIT OR Apache-2.0 | LICENSE.APACHE (text-59d8f0ba87), LICENSE.MIT (text-1876d90fad) |
| [naga-types](https://github.com/gfx-rs/wgpu) | 30.0.1 | MIT OR Apache-2.0 | LICENSE.APACHE (text-59d8f0ba87), LICENSE.MIT (text-1876d90fad) |
| [ndarray](https://github.com/rust-ndarray/ndarray) | 0.17.2 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-272a160fd2) |
| [nix](https://github.com/nix-rust/nix) | 0.28.0 | MIT | LICENSE (text-20813fc18e) |
| [nix](https://github.com/nix-rust/nix) | 0.31.3 | MIT | LICENSE (text-20813fc18e) |
| [nom](https://github.com/rust-bakery/nom) | 8.0.0 | MIT | LICENSE (text-8f22db49e2) |
| [nom-language](https://github.com/rust-bakery/nom) | 0.1.0 | MIT | none |
| [num-bigint](https://github.com/rust-num/num-bigint) | 0.4.8 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-c25311c4c6) |
| [num-complex](https://github.com/rust-num/num-complex) | 0.4.6 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-c25311c4c6) |
| [num-conv](https://github.com/jhpratt/num-conv) | 0.2.2 | MIT OR Apache-2.0 | LICENSE-Apache (text-59d8f0ba87), LICENSE-MIT (text-5e7a18f489) |
| [num-integer](https://github.com/rust-num/num-integer) | 0.1.47 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-c25311c4c6) |
| [num-rational](https://github.com/rust-num/num-rational) | 0.4.2 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-c25311c4c6) |
| [num-traits](https://github.com/rust-num/num-traits) | 0.2.19 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-c25311c4c6) |
| [objc-sys](https://github.com/madsmtm/objc2) | 0.3.5 | MIT | none |
| [objc2](https://github.com/madsmtm/objc2) | 0.5.3 | MIT | none |
| [objc2](https://github.com/madsmtm/objc2) | 0.6.5 | MIT | none |
| [objc2-app-kit](https://github.com/madsmtm/objc2) | 0.2.2 | MIT | none |
| [objc2-app-kit](https://github.com/madsmtm/objc2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | none |
| [objc2-audio-toolbox](https://github.com/madsmtm/objc2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | none |
| [objc2-av-foundation](https://github.com/madsmtm/objc2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | none |
| [objc2-cloud-kit](https://github.com/madsmtm/objc2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | none |
| [objc2-core-audio](https://github.com/madsmtm/objc2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | none |
| [objc2-core-audio-types](https://github.com/madsmtm/objc2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | none |
| [objc2-core-data](https://github.com/madsmtm/objc2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | none |
| [objc2-core-foundation](https://github.com/madsmtm/objc2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | none |
| [objc2-core-graphics](https://github.com/madsmtm/objc2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | none |
| [objc2-core-image](https://github.com/madsmtm/objc2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | none |
| [objc2-core-location](https://github.com/madsmtm/objc2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | none |
| [objc2-core-media](https://github.com/madsmtm/objc2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | none |
| [objc2-core-text](https://github.com/madsmtm/objc2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | none |
| [objc2-core-video](https://github.com/madsmtm/objc2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | none |
| [objc2-encode](https://github.com/madsmtm/objc2) | 4.1.0 | MIT | none |
| [objc2-foundation](https://github.com/madsmtm/objc2) | 0.2.2 | MIT | none |
| [objc2-foundation](https://github.com/madsmtm/objc2) | 0.3.2 | MIT | none |
| [objc2-io-surface](https://github.com/madsmtm/objc2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | none |
| [objc2-javascript-core](https://github.com/madsmtm/objc2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | none |
| [objc2-metal](https://github.com/madsmtm/objc2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | none |
| [objc2-pdf-kit](https://github.com/madsmtm/objc2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | none |
| [objc2-quartz-core](https://github.com/madsmtm/objc2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | none |
| [objc2-security](https://github.com/madsmtm/objc2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | none |
| [objc2-user-notifications](https://github.com/madsmtm/objc2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | none |
| [objc2-web-kit](https://github.com/madsmtm/objc2) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | none |
| [once_cell](https://github.com/matklad/once_cell) | 1.21.4 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-fe2a981798) |
| [opaque-debug](https://github.com/RustCrypto/utils) | 0.3.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-345dcdc1b3) |
| [opus-pure](https://github.com/stephenberry/opus-pure) | 0.2.7 | BSD-3-Clause | LICENSE (text-a8a5237460) |
| [opuscule](https://github.com/bryal/opuscule) | 0.2.2 | MPL-2.0 | LICENSE (text-e8ba82e63b), LICENSE-XIPH (text-f8bf8be74e) |
| [owned_ttf_parser](https://github.com/alexheretic/owned-ttf-parser) | 0.25.1 | Apache-2.0 | LICENSE (text-59d8f0ba87) |
| [p256](https://github.com/RustCrypto/elliptic-curves/tree/master/p256) | 0.13.2 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-95df82bec5) |
| [p256](https://github.com/RustCrypto/elliptic-curves) | 0.14.0 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-aa08447b29) |
| [p384](https://github.com/RustCrypto/elliptic-curves) | 0.14.0 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-d33a4a90fe) |
| [parking_lot](https://github.com/Amanieu/parking_lot) | 0.12.5 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-2810737fc5) |
| [parking_lot_core](https://github.com/Amanieu/parking_lot) | 0.9.12 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-2810737fc5) |
| [parlance](https://github.com/linebender/parley) | 0.1.1 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-08df299cbd) |
| [parley](https://github.com/linebender/parley) | 0.12.0 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-08df299cbd) |
| [parley_data](https://github.com/linebender/parley) | 0.12.0 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-08df299cbd) |
| [parley_emoji](https://github.com/linebender/parley) | 0.12.0 | MIT | LICENSE-MIT (text-9a543fb51e) |
| [parley_engine](https://github.com/linebender/parley) | 0.12.0 | Apache-2.0 OR MIT | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-621e9bb60d) |
| [pem-rfc7468](https://github.com/RustCrypto/formats) | 1.0.0 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-e2ec694809) |
| [percent-encoding](https://github.com/servo/rust-url/) | 2.3.2 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-754203e3cf) |
| [phf](https://github.com/rust-phf/rust-phf) | 0.11.3 | MIT | LICENSE (text-1c1151f8ed) |
| [phf_shared](https://github.com/rust-phf/rust-phf) | 0.11.3 | MIT | LICENSE (text-1c1151f8ed) |
| [pico-args](https://github.com/RazrFalcon/pico-args) | 0.5.0 | MIT | LICENSE (text-c60df383f3) |
| [pin-project-lite](https://github.com/taiki-e/pin-project-lite) | 0.2.17 | Apache-2.0 OR MIT | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-fe2a981798) |
| [pkcs8](https://github.com/RustCrypto/formats) | 0.11.0 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-192e528aae) |
| [png](https://github.com/image-rs/image-png) | 0.17.16 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-eb328b0264) |
| [png](https://github.com/image-rs/image-png) | 0.18.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-eb328b0264) |
| [pollster](https://github.com/zesterer/pollster) | 1.0.1 | Apache-2.0/MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-31639cdc35) |
| [poly1305](https://github.com/RustCrypto/universal-hashes) | 0.9.1 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-d86e43c194) |
| [polyval](https://github.com/RustCrypto/universal-hashes) | 0.6.2 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-21eae17c9a) |
| [polyval](https://github.com/RustCrypto/universal-hashes) | 0.7.3 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-ef7820cdb3) |
| [portable-atomic](https://github.com/taiki-e/portable-atomic) | 1.15.0 | Apache-2.0 OR MIT | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-fe2a981798) |
| [portable-pty](https://github.com/wezterm/wezterm) | 0.9.0 | MIT | LICENSE.md (text-2f6dd05215) |
| [potential_utf](https://github.com/unicode-org/icu4x) | 0.1.6 | Unicode-3.0 | LICENSE (text-96fb22b42a) |
| [powerfmt](https://github.com/jhpratt/powerfmt) | 0.2.1 | MIT OR Apache-2.0 | LICENSE-Apache (text-ad90af82d7), LICENSE-MIT (text-93bb3b571e) |
| [ppv-lite86](https://github.com/cryptocorrosion/cryptocorrosion) | 0.2.21 | MIT OR Apache-2.0 | LICENSE-APACHE (text-a7f712fe28), LICENSE-MIT (text-6dc6d588fd) |
| [primal-check](https://github.com/huonw/primal) | 0.3.4 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-d18850c8a5) |
| [primefield](https://github.com/RustCrypto/elliptic-curves) | 0.14.0 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-c9a2fe7c90) |
| [primeorder](https://github.com/RustCrypto/elliptic-curves/tree/master/primeorder) | 0.13.6 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-95df82bec5) |
| [primeorder](https://github.com/RustCrypto/elliptic-curves) | 0.14.0 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-95df82bec5) |
| [profiling](https://github.com/aclysma/profiling) | 1.0.18 | MIT OR Apache-2.0 | none |
| [prost](https://github.com/tokio-rs/prost) | 0.14.6 | Apache-2.0 | LICENSE (text-0ffddef9e4) |
| [pulldown-cmark](https://github.com/raphlinus/pulldown-cmark) | 0.13.6 | MIT | LICENSE (text-f247ba614a) |
| [pxfm](https://github.com/awxkee/pxfm) | 0.1.30 | BSD-3-Clause OR Apache-2.0 | LICENSE-APACHE.md (text-642fcbed26), LICENSE.md (text-93d059f39a) |
| [quick-error](http://github.com/tailhook/quick-error) | 2.0.1 | MIT/Apache-2.0 | LICENSE-APACHE (text-958e28cd3f), LICENSE-MIT (text-f8045e4596) |
| [quick-xml](https://github.com/tafia/quick-xml) | 0.42.0 | MIT | LICENSE-MIT.md (text-5e15bebf0f) |
| [rand](https://github.com/rust-random/rand) | 0.10.5 | MIT OR Apache-2.0 | COPYRIGHT (text-5b7abe7320), LICENSE-APACHE (text-2e2b94025b), LICENSE-MIT (text-d13eb3644f) |
| [rand](https://github.com/rust-random/rand) | 0.9.5 | MIT OR Apache-2.0 | COPYRIGHT (text-fbe36b2f9c), LICENSE-APACHE (text-2e2b94025b), LICENSE-MIT (text-d13eb3644f) |
| [rand_chacha](https://github.com/rust-random/rand) | 0.9.0 | MIT OR Apache-2.0 | COPYRIGHT (text-fbe36b2f9c), LICENSE-APACHE (text-2e2b94025b), LICENSE-MIT (text-d13eb3644f) |
| [rand_core](https://github.com/rust-random/rand_core) | 0.10.1 | MIT OR Apache-2.0 | COPYRIGHT (text-78017899fb), LICENSE-APACHE (text-5a9d856040), LICENSE-MIT (text-f19347226b) |
| [rand_core](https://github.com/rust-random/rand) | 0.6.4 | MIT OR Apache-2.0 | COPYRIGHT (text-fbe36b2f9c), LICENSE-APACHE (text-5a9d856040), LICENSE-MIT (text-d13eb3644f) |
| [rand_core](https://github.com/rust-random/rand) | 0.9.5 | MIT OR Apache-2.0 | COPYRIGHT (text-fbe36b2f9c), LICENSE-APACHE (text-5a9d856040), LICENSE-MIT (text-d13eb3644f) |
| [rand_distr](https://github.com/rust-random/rand_distr) | 0.6.0 | MIT OR Apache-2.0 | COPYRIGHT (text-fbe36b2f9c), LICENSE-APACHE (text-5a9d856040), LICENSE-MIT (text-d4039af647) |
| [rapidhash](https://github.com/hoxxep/rapidhash) | 4.5.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-f4f15d21d3), LICENSE-MIT (text-8accb71a07) |
| [ratex-font](https://github.com/erweixin/RaTeX) | 0.1.15 | MIT | none |
| [ratex-font-loader](https://github.com/erweixin/RaTeX) | 0.1.15 | MIT | none |
| [ratex-katex-fonts](https://github.com/erweixin/RaTeX) | 0.1.15 | MIT | fonts/FONT_NOTICE.txt (text-e006812da8), fonts/OFL.txt (text-0339f4642e) |
| [ratex-layout](https://github.com/erweixin/RaTeX) | 0.1.15 | MIT | none |
| [ratex-lexer](https://github.com/erweixin/RaTeX) | 0.1.15 | MIT | none |
| [ratex-parser](https://github.com/erweixin/RaTeX) | 0.1.15 | MIT | none |
| [ratex-render](https://github.com/erweixin/RaTeX) | 0.1.15 | MIT | none |
| [ratex-types](https://github.com/erweixin/RaTeX) | 0.1.15 | MIT | none |
| [ratex-unicode-font](https://github.com/erweixin/RaTeX) | 0.1.15 | MIT | none |
| [raw-window-handle](https://github.com/rust-windowing/raw-window-handle) | 0.6.2 | MIT OR Apache-2.0 OR Zlib | LICENSE-APACHE.md (text-59d8f0ba87), LICENSE-MIT.md (text-279ce0b86b), LICENSE-ZLIB.md (text-6533009df0) |
| [raw-window-metal](https://github.com/rust-windowing/raw-window-metal) | 1.1.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-fe2a981798) |
| [rawpointer](https://github.com/bluss/rawpointer/) | 0.2.1 | MIT/Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-f6b06eca85) |
| [rcgen](https://github.com/rustls/rcgen) | 0.14.12 | MIT OR Apache-2.0 | LICENSE (text-6d4c2442dd) |
| [read-fonts](https://github.com/googlefonts/fontations) | 0.41.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-105b5c924c), LICENSE-MIT (text-ba498e49a7) |
| [realfft](https://github.com/HEnquist/realfft) | 3.5.1 | MIT | LICENSE (text-e32a1b6b19) |
| [regex](https://github.com/rust-lang/regex) | 1.13.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-c25311c4c6) |
| [regex-automata](https://github.com/rust-lang/regex) | 0.4.18 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-c25311c4c6) |
| [regex-lite](https://github.com/rust-lang/regex) | 0.1.9 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-c25311c4c6) |
| [regex-syntax](https://github.com/rust-lang/regex) | 0.8.11 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-c25311c4c6), src/unicode_tables/LICENSE-UNICODE (text-31ce8f0817) |
| [resvg](https://github.com/linebender/resvg) | 0.45.1 | Apache-2.0 OR MIT | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-c79f43bac7) |
| [rfc6979](https://github.com/RustCrypto/signatures) | 0.6.0 | Apache-2.0 OR MIT | LICENSE-APACHE (text-6d72a88e60), LICENSE-MIT (text-c265144174) |
| [rfd](https://github.com/PolyMeilex/rfd) | 0.17.2 | MIT | LICENSE (text-1a706847b4), src/backend/xdg_desktop_portal/window_identifier/LICENSE (text-2e902d78c7) |
| [rgb](https://github.com/kornelski/rust-rgb) | 0.8.53 | MIT | LICENSE (text-0ec5ba7347) |
| [ring](https://github.com/briansmith/ring) | 0.17.14 | Apache-2.0 AND ISC | LICENSE (text-75478cf1cc), LICENSE-BoringSSL (text-66787b1343), LICENSE-other-bits (text-e17252e463), src/polyfill/once_cell/LICENSE-APACHE (text-0ffddef9e4), src/polyfill/once_cell/LICENSE-MIT (text-8a17b23e46), third_party/fiat/LICENSE (text-7978017917) |
| [roxmltree](https://github.com/RazrFalcon/roxmltree) | 0.20.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-8043e674fa) |
| [rubato](https://github.com/HEnquist/rubato) | 5.1.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-5178cc5a51), LICENSE.txt (text-73cee9c90e) |
| rune | 0.0.1 | MIT | LICENSE of its repository (text-7cc8532729), assets/IBMPlexMono-LICENSE.txt (text-1dac2b307c), assets/Inter-LICENSE.txt (text-b90a800cbf), src/liquid-LICENSE (text-bc2028cd26) |
| rune-kit | 0.0.1 | MIT | LICENSE of its repository (text-7cc8532729) |
| rune-mermaid | 0.0.1 | MIT | LICENSE of its repository (text-7cc8532729) |
| rune-motion | 0.1.0 | MIT | LICENSE of its repository (text-7cc8532729) |
| rune-staging | 0.0.1 | MIT | LICENSE of its repository (text-7cc8532729) |
| rune-taffy | 0.0.1 | MIT | LICENSE of its repository (text-7cc8532729) |
| [rust-embed](https://pyrossh.dev/repos/rust-embed) | 8.13.0 | MIT | LICENSE (text-4aa12cf45a) |
| [rust-embed-utils](https://pyrossh.dev/repos/rust-embed) | 8.13.0 | MIT | LICENSE (text-4aa12cf45a) |
| [rustc-demangle](https://github.com/rust-lang/rustc-demangle) | 0.1.28 | MIT/Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-6bf6d79db7) |
| [rustc-hash](https://github.com/rust-lang-nursery/rustc-hash) | 1.1.0 | Apache-2.0/MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-fe2a981798) |
| [rustc-hash](https://github.com/rust-lang/rustc-hash) | 2.1.3 | Apache-2.0 OR MIT | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-fe2a981798) |
| [rustfft](https://github.com/ejmahler/RustFFT) | 6.4.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-958e28cd3f), LICENSE-MIT (text-fd2a7b88eb) |
| [rustix](https://github.com/bytecodealliance/rustix) | 1.1.6 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | COPYRIGHT (text-175bdea6e6), LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-fe2a981798) |
| [rustls](https://github.com/rustls/rustls) | 0.23.46 | Apache-2.0 OR ISC OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-ISC (text-a5ce8e4f1a), LICENSE-MIT (text-37d4e1d495) |
| [rustls-native-certs](https://github.com/rustls/rustls-native-certs) | 0.7.3 | Apache-2.0 OR ISC OR MIT | LICENSE (text-655542b0b1), LICENSE-APACHE (text-0ffddef9e4), LICENSE-ISC (text-a5ce8e4f1a), LICENSE-MIT (text-37d4e1d495) |
| [rustls-pemfile](https://github.com/rustls/pemfile) | 2.2.0 | Apache-2.0 OR ISC OR MIT | LICENSE (text-1426b2bea7), LICENSE-APACHE (text-0ffddef9e4), LICENSE-ISC (text-a5ce8e4f1a), LICENSE-MIT (text-37d4e1d495) |
| [rustls-pki-types](https://github.com/rustls/pki-types) | 1.16.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-2e9b290051), LICENSE-MIT (text-43d78f3759) |
| [rustls-webpki](https://github.com/rustls/webpki) | 0.103.17 | ISC | LICENSE (text-5ed8bd6ad7) |
| [same-file](https://github.com/BurntSushi/same-file) | 1.0.6 | Unlicense/MIT | COPYING (text-7e7a2c785f), LICENSE-MIT (text-dd83c703f6), UNLICENSE (text-2069c208cb) |
| [scopeguard](https://github.com/bluss/scopeguard) | 1.2.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-4e212f4528) |
| [sctp-proto](https://github.com/algesten/sctp-proto) | 0.10.9 | MIT OR Apache-2.0 | LICENSE-APACHE (text-50a976e668), LICENSE-MIT (text-17a020c4ee) |
| [sec1](https://github.com/RustCrypto/formats/tree/master/sec1) | 0.7.3 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-5ed4eec42d) |
| [sec1](https://github.com/RustCrypto/formats) | 0.8.1 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-84d7eea562) |
| [security-framework](https://github.com/kornelski/rust-security-framework) | 2.11.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-1705306625) |
| [security-framework-sys](https://github.com/kornelski/rust-security-framework) | 2.17.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-1705306625) |
| [serde](https://github.com/serde-rs/serde) | 1.0.229 | MIT OR Apache-2.0 | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-fe2a981798) |
| [serde_core](https://github.com/serde-rs/serde) | 1.0.229 | MIT OR Apache-2.0 | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-fe2a981798) |
| [serde_json](https://github.com/serde-rs/json) | 1.0.154 | MIT OR Apache-2.0 | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-fe2a981798) |
| [serial2](https://github.com/de-vri-es/serial2-rs) | 0.2.39 | BSD-2-Clause OR Apache-2.0 | LICENSE-APACHE (text-7435491916), LICENSE-BSD (text-7214baba49) |
| [sha1](https://github.com/RustCrypto/hashes) | 0.11.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-3278167e36) |
| [sha2](https://github.com/RustCrypto/hashes) | 0.10.9 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-5327d3e76b) |
| [sha2](https://github.com/RustCrypto/hashes) | 0.11.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-3278167e36) |
| [shell-words](https://github.com/tmiasko/shell-words) | 1.1.1 | MIT/Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-9cc22f5f36) |
| [signature](https://github.com/RustCrypto/traits) | 3.0.0 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-c265144174) |
| [simd-adler32](https://github.com/mcountryman/simd-adler32) | 0.3.10 | MIT | LICENSE.md (text-dc667681a0) |
| [simdutf8](https://github.com/rusticstuff/simdutf8) | 0.1.5 | MIT OR Apache-2.0 | LICENSE-Apache (text-59d8f0ba87), LICENSE-MIT (text-7c9b48b52d) |
| [simplecss](https://github.com/linebender/simplecss) | 0.2.2 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-a1bcbaa2f3) |
| [siphasher](https://github.com/jedisct1/rust-siphash) | 1.0.4 | MIT OR Apache-2.0 | COPYING (text-341dab01c1), LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-fe2a981798) |
| [skrifa](https://github.com/googlefonts/fontations) | 0.44.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-105b5c924c), LICENSE-MIT (text-ba498e49a7) |
| [slab](https://github.com/tokio-rs/slab) | 0.4.12 | MIT | LICENSE (text-075c358104) |
| [slotmap](https://github.com/orlp/slotmap) | 1.1.1 | Zlib | LICENSE (text-e9e88becb8) |
| [smallvec](https://github.com/servo/rust-smallvec) | 1.16.5 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-2736d79cae) |
| [smol_str](https://github.com/rust-analyzer/smol_str) | 0.2.2 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-fe2a981798) |
| [sonora](https://github.com/dignifiedquire/sonora) | 0.3.0 | BSD-3-Clause | LICENSE (text-8b638e00e0) |
| [sonora-aec3](https://github.com/dignifiedquire/sonora) | 0.3.0 | BSD-3-Clause | none |
| [sonora-agc2](https://github.com/dignifiedquire/sonora) | 0.3.0 | BSD-3-Clause | LICENSE (text-8b638e00e0) |
| [sonora-common-audio](https://github.com/dignifiedquire/sonora) | 0.3.0 | BSD-3-Clause | LICENSE (text-8b638e00e0) |
| [sonora-fft](https://github.com/dignifiedquire/sonora) | 0.3.0 | BSD-3-Clause | LICENSE (text-8b638e00e0) |
| [sonora-ns](https://github.com/dignifiedquire/sonora) | 0.3.0 | BSD-3-Clause | LICENSE (text-8b638e00e0) |
| [sonora-simd](https://github.com/dignifiedquire/sonora) | 0.3.0 | BSD-3-Clause | LICENSE (text-8b638e00e0) |
| [spki](https://github.com/RustCrypto/formats) | 0.8.1 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-84d7eea562) |
| [stable_deref_trait](https://github.com/storyyeller/stable_deref_trait) | 1.2.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-194d6cf951) |
| [static_assertions](https://github.com/nvzqz/static-assertions-rs) | 1.1.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-8ec9de4a83) |
| [str0m](https://github.com/algesten/str0m) | 0.26.0 | MIT OR Apache-2.0 | LICENSE-MIT.txt (text-a243a22ce7), src/packet/LICENSE-APACHE.txt (text-0ffddef9e4) |
| [str0m-proto](https://github.com/algesten/str0m) | 0.8.0 | MIT OR Apache-2.0 | none |
| [strength_reduce](http://github.com/ejmahler/strength_reduce) | 0.2.4 | MIT OR Apache-2.0 | LICENSE-APACHE (text-958e28cd3f), LICENSE-MIT (text-fd2a7b88eb) |
| [strict-num](https://github.com/RazrFalcon/strict-num) | 0.1.1 | MIT | LICENSE (text-3f5e640ded) |
| [string-interner](https://github.com/robbepop/string-interner) | 0.20.0 | MIT/Apache-2.0 | LICENSE-APACHE (text-c1c7026189), LICENSE-MIT (text-44ff0998a3) |
| [subtle](https://github.com/dalek-cryptography/subtle) | 2.6.1 | BSD-3-Clause | LICENSE (text-4054646063) |
| [svgtypes](https://github.com/linebender/svgtypes) | 0.15.3 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-fe76f771cc) |
| [swash](https://github.com/dfrg/swash) | 0.2.10 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-715c74e04a) |
| [symphonia](https://github.com/pdeljanov/Symphonia) | 0.5.5 | MPL-2.0 | none |
| [symphonia-codec-vorbis](https://github.com/pdeljanov/Symphonia) | 0.5.5 | MPL-2.0 | none |
| [symphonia-core](https://github.com/pdeljanov/Symphonia) | 0.5.5 | MPL-2.0 | none |
| [symphonia-format-mkv](https://github.com/pdeljanov/Symphonia) | 0.5.5 | MPL-2.0 | none |
| [symphonia-format-ogg](https://github.com/pdeljanov/Symphonia) | 0.5.5 | MPL-2.0 | none |
| [symphonia-metadata](https://github.com/pdeljanov/Symphonia) | 0.5.5 | MPL-2.0 | none |
| [symphonia-utils-xiph](https://github.com/pdeljanov/Symphonia) | 0.5.5 | MPL-2.0 | none |
| [sys-locale](https://github.com/1Password/sys-locale) | 0.3.2 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-e94e64cdcf) |
| [system-fonts](https://github.com/yijehyung/system-fonts) | 0.1.2 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-0c69cd746a) |
| [taffy](https://github.com/DioxusLabs/taffy) | 0.15.1 | MIT | none |
| [tar](https://github.com/composefs/tar-rs) | 0.4.47 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-0f1e4f4df4) |
| [thiserror](https://github.com/dtolnay/thiserror) | 1.0.69 | MIT OR Apache-2.0 | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-fe2a981798) |
| [thiserror](https://github.com/dtolnay/thiserror) | 2.0.21 | MIT OR Apache-2.0 | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-fe2a981798) |
| [time](https://github.com/time-rs/time) | 0.3.55 | MIT OR Apache-2.0 | LICENSE-Apache (text-59d8f0ba87), LICENSE-MIT (text-a8f60d2a64) |
| [time-core](https://github.com/time-rs/time) | 0.1.9 | MIT OR Apache-2.0 | LICENSE-Apache (text-59d8f0ba87), LICENSE-MIT (text-a8f60d2a64) |
| [tiny-skia](https://github.com/RazrFalcon/tiny-skia) | 0.11.4 | BSD-3-Clause | LICENSE (text-9c6b11f6a8) |
| [tiny-skia-path](https://github.com/RazrFalcon/tiny-skia/tree/master/path) | 0.11.4 | BSD-3-Clause | LICENSE (text-9c6b11f6a8) |
| [tinystr](https://github.com/unicode-org/icu4x) | 0.8.5 | Unicode-3.0 | LICENSE (text-96fb22b42a) |
| [tinyvec](https://github.com/Lokathor/tinyvec) | 1.13.3 | Zlib OR Apache-2.0 OR MIT | LICENSE-APACHE.md (text-0ffddef9e4), LICENSE-MIT.md (text-fe2a981798), LICENSE-ZLIB.md (text-7ab00508d3) |
| [tracing](https://github.com/tokio-rs/tracing) | 0.1.44 | MIT | LICENSE (text-ef44c1fd00) |
| [tracing-core](https://github.com/tokio-rs/tracing) | 0.1.36 | MIT | LICENSE (text-ef44c1fd00), src/spin/LICENSE (text-ba542141ce) |
| [tract-core](https://github.com/sonos/tract) | 0.23.12 | MIT OR Apache-2.0 | LICENSE (text-be3fdca892), LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-fe2a981798) |
| [tract-data](https://github.com/sonos/tract) | 0.23.12 | MIT OR Apache-2.0 | LICENSE (text-be3fdca892), LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-fe2a981798) |
| [tract-extra](https://github.com/sonos/tract) | 0.23.12 | MIT OR Apache-2.0 | none |
| [tract-hir](https://github.com/sonos/tract) | 0.23.12 | MIT OR Apache-2.0 | LICENSE (text-be3fdca892), LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-fe2a981798) |
| [tract-linalg](https://github.com/sonos/tract) | 0.23.12 | MIT OR Apache-2.0 | LICENSE (text-be3fdca892), LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-fe2a981798) |
| [tract-nnef](https://github.com/sonos/tract) | 0.23.12 | MIT OR Apache-2.0 | LICENSE (text-be3fdca892), LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-fe2a981798) |
| [tract-onnx](https://github.com/sonos/tract) | 0.23.12 | MIT OR Apache-2.0 | LICENSE (text-be3fdca892), LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-fe2a981798) |
| [tract-onnx-opl](https://github.com/sonos/tract) | 0.23.12 | MIT OR Apache-2.0 | LICENSE (text-be3fdca892), LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-fe2a981798) |
| [transpose](https://github.com/ejmahler/transpose) | 0.2.3 | MIT OR Apache-2.0 | LICENSE-APACHE (text-3b6467cd98), LICENSE-MIT (text-5f4abef563) |
| [ttf-parser](https://github.com/harfbuzz/ttf-parser) | 0.25.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-fe76f771cc) |
| [typed-path](https://github.com/chipsenkbeil/typed-path) | 0.13.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-fe2a981798) |
| [typeid](https://github.com/dtolnay/typeid) | 1.0.3 | MIT OR Apache-2.0 | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-fe2a981798) |
| [typenum](https://github.com/paholg/typenum) | 1.20.1 | MIT OR Apache-2.0 | LICENSE (text-db11fec994), LICENSE-APACHE (text-3c2971a948), LICENSE-MIT (text-574f47f354) |
| [unicase](https://github.com/seanmonstar/unicase) | 2.10.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-b37e6300be) |
| [unicode-ident](https://github.com/dtolnay/unicode-ident) | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-fe2a981798), LICENSE-UNICODE (text-21b7ffe462) |
| [unicode-normalization](https://github.com/unicode-rs/unicode-normalization) | 0.1.26 | (MIT OR Apache-2.0) AND Unicode-3.0 | COPYRIGHT (text-9fba058782), LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-d1442c3bc8), LICENSE-UNICODE (text-21b7ffe462) |
| [unicode-segmentation](https://github.com/unicode-rs/unicode-segmentation) | 1.13.3 | MIT OR Apache-2.0 | COPYRIGHT (text-9fba058782), LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-d1442c3bc8) |
| [unicode-width](https://github.com/unicode-rs/unicode-width) | 0.2.3 | MIT OR Apache-2.0 | COPYRIGHT (text-9fba058782), LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-d1442c3bc8) |
| [universal-hash](https://github.com/RustCrypto/traits) | 0.5.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-6763f071cc) |
| [universal-hash](https://github.com/RustCrypto/traits) | 0.6.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-df9700f6e9) |
| [untrusted](https://github.com/briansmith/untrusted) | 0.9.0 | ISC | LICENSE.txt (text-d6a918d9be) |
| [ureq](https://github.com/algesten/ureq) | 2.12.1 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-5fb79267f1), src/chunked/LICENSE-APACHE (text-0ffddef9e4), src/chunked/LICENSE-MIT (text-271027c168) |
| [url](https://github.com/servo/rust-url) | 2.5.8 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-754203e3cf) |
| [usvg](https://github.com/linebender/resvg) | 0.45.1 | Apache-2.0 OR MIT | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-c79f43bac7) |
| [utf8_iter](https://github.com/hsivonen/utf8_iter) | 1.1.0 | Apache-2.0 OR MIT | COPYRIGHT (text-0636525ad3), LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-69fb5adae1) |
| [utf_types](https://github.com/hsivonen/utf_types) | 1.0.0 | Apache-2.0 OR MIT | COPYRIGHT (text-2cc17dd562), LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-69fb5adae1) |
| [uuid](https://github.com/uuid-rs/uuid) | 1.29.1 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-de1bcb73d8) |
| [vt100](https://github.com/doy/vt100-rust) | 0.18.1 | MIT | LICENSE (text-9ad0142f5d) |
| [vte](https://github.com/alacritty/vte) | 0.15.0 | Apache-2.0 OR MIT | LICENSE-APACHE (text-59d8f0ba87), LICENSE-MIT (text-3e5a3d0aa7) |
| [walkdir](https://github.com/BurntSushi/walkdir) | 2.5.0 | Unlicense/MIT | COPYING (text-7e7a2c785f), LICENSE-MIT (text-952115fb93), UNLICENSE (text-2069c208cb) |
| [walkdir](https://github.com/BurntSushi/walkdir) | 3.1.1 | Unlicense OR MIT | COPYING (text-7e7a2c785f), LICENSE-MIT (text-952115fb93), UNLICENSE (text-2069c208cb) |
| [webm-iterable](https://github.com/austinleroy/webm-iterable) | 0.7.1 | MIT | LICENSE (text-2d300d93e5) |
| [webpki-roots](https://github.com/rustls/webpki-roots) | 0.26.11 | CDLA-Permissive-2.0 | LICENSE (text-44912421a0) |
| [webpki-roots](https://github.com/rustls/webpki-roots) | 1.0.12 | CDLA-Permissive-2.0 | LICENSE (text-44912421a0) |
| [wgpu](https://github.com/gfx-rs/wgpu) | 30.0.1 | MIT OR Apache-2.0 | LICENSE.APACHE (text-59d8f0ba87), LICENSE.MIT (text-1876d90fad) |
| [wgpu-core](https://github.com/gfx-rs/wgpu) | 30.0.1 | MIT OR Apache-2.0 | LICENSE.APACHE (text-59d8f0ba87), LICENSE.MIT (text-1876d90fad) |
| [wgpu-core-deps-apple](https://github.com/gfx-rs/wgpu) | 30.0.1 | MIT OR Apache-2.0 | LICENSE.APACHE (text-59d8f0ba87), LICENSE.MIT (text-1876d90fad) |
| [wgpu-hal](https://github.com/gfx-rs/wgpu) | 30.0.1 | MIT OR Apache-2.0 | LICENSE.APACHE (text-59d8f0ba87), LICENSE.MIT (text-1876d90fad) |
| [wgpu-naga-bridge](https://github.com/gfx-rs/wgpu) | 30.0.1 | MIT OR Apache-2.0 | LICENSE.APACHE (text-59d8f0ba87), LICENSE.MIT (text-1876d90fad) |
| [wgpu-types](https://github.com/gfx-rs/wgpu) | 30.0.1 | MIT OR Apache-2.0 | LICENSE.APACHE (text-59d8f0ba87), LICENSE.MIT (text-1876d90fad) |
| [windowfunctions](https://github.com/HEnquist/windowfunctions-rs) | 0.1.1 | MIT | LICENSE.txt (text-8720e7f0c8) |
| [winit](https://github.com/rust-windowing/winit) | 0.30.13 | Apache-2.0 | LICENSE (text-958e28cd3f) |
| [wnaf](https://github.com/RustCrypto/elliptic-curves) | 0.14.1 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-8e2f3b394e) |
| [writeable](https://github.com/unicode-org/icu4x) | 0.6.4 | Unicode-3.0 | LICENSE (text-96fb22b42a) |
| [x25519-dalek](https://github.com/dalek-cryptography/curve25519-dalek/tree/main/x25519-dalek) | 2.0.1 | BSD-3-Clause | LICENSE (text-37a6d9001d) |
| [x25519-dalek](https://github.com/dalek-cryptography/curve25519-dalek/tree/main/x25519-dalek) | 3.0.0 | BSD-3-Clause | LICENSE (text-37a6d9001d) |
| [x509-cert](https://github.com/RustCrypto/formats) | 0.3.2 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-e2ec694809) |
| [xattr](https://github.com/Stebalien/xattr) | 1.7.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-b6191798a5) |
| [xmlwriter](https://github.com/RazrFalcon/xmlwriter) | 0.1.0 | MIT | LICENSE (text-2d34dcfc79) |
| [yasna](https://github.com/qnighy/yasna.rs) | 0.6.0 | MIT OR Apache-2.0 | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-586a60c82d) |
| [yazi](https://github.com/dfrg/yazi) | 0.2.2 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-715c74e04a) |
| [yoke](https://github.com/unicode-org/icu4x) | 0.8.4 | Unicode-3.0 | LICENSE (text-96fb22b42a) |
| [zeno](https://github.com/dfrg/zeno) | 0.3.3 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-715c74e04a) |
| [zerocopy](https://github.com/google/zerocopy) | 0.8.63 | BSD-2-Clause OR Apache-2.0 OR MIT | LICENSE-APACHE (text-534e8240bf), LICENSE-BSD (text-25c95a7b50), LICENSE-MIT (text-bc6715c4aa) |
| [zerofrom](https://github.com/unicode-org/icu4x) | 0.1.8 | Unicode-3.0 | LICENSE (text-96fb22b42a) |
| [zeroize](https://github.com/RustCrypto/utils) | 1.9.1 | Apache-2.0 OR MIT | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-7512450f46) |
| [zerotrie](https://github.com/unicode-org/icu4x) | 0.2.5 | Unicode-3.0 | LICENSE (text-96fb22b42a) |
| [zerovec](https://github.com/unicode-org/icu4x) | 0.11.9 | Unicode-3.0 | LICENSE (text-96fb22b42a) |
| [zip](https://github.com/zip-rs/zip2.git) | 2.6.1 | MIT | LICENSE (text-6b73e94dc5) |
| [zip](https://github.com/zip-rs/zip2) | 9.5.1 | MIT | LICENSE (text-ba542141ce) |
| [zlib-rs](https://github.com/trifectatechfoundation/zlib-rs) | 0.6.8 | Zlib | LICENSE (text-c92308dba0) |
| [zmij](https://github.com/dtolnay/zmij) | 1.0.23 | MIT | LICENSE-MIT (text-fe2a981798) |
| [zopfli](https://github.com/zopfli-rs/zopfli) | 0.8.4 | Apache-2.0 | COPYING (text-ee1be5bffa) |
| [zune-core](https://github.com/etemesi254/zune-image) | 0.5.3 | MIT OR Apache-2.0 OR Zlib | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-ef6e07485b), LICENSE-ZLIB (text-a543ea5b5c) |
| [zune-jpeg](https://github.com/etemesi254/zune-image/tree/dev/crates/zune-jpeg) | 0.5.15 | MIT OR Apache-2.0 OR Zlib | LICENSE-APACHE (text-0ffddef9e4), LICENSE-MIT (text-ef6e07485b), LICENSE-ZLIB (text-a543ea5b5c) |

## Text from the top of the library's repository

These are folders of a larger repository. Their own folder holds no licence of its own; the text is the
repository's.

- rune 0.0.1
- rune-kit 0.0.1
- rune-mermaid 0.0.1
- rune-motion 0.1.0
- rune-staging 0.0.1
- rune-taffy 0.0.1

## Fonts

Compiled in from `apps/native/assets/fonts`: `AtkinsonHyperlegibleMono-Variable.ttf`, `AtkinsonHyperlegibleNext-Italic-Variable.ttf`, `AtkinsonHyperlegibleNext-Variable.ttf`, `Figtree-Italic-Variable.ttf`, `Figtree-Variable.ttf`, `Geist-Italic-Variable.ttf`, `Geist-Medium.ttf`, `Geist-Regular.ttf`, `Geist-Variable.ttf`, `GeistMono-Variable.ttf`, `Inter-Italic-Variable.ttf`, `Inter-Variable.ttf`, `JetBrainsMono-Variable.ttf`, `PaperMono-Variable.ttf`. Their licences:

- ATKINSON-MONO-OFL.txt (text-1587066741)
- ATKINSON-NEXT-OFL.txt (text-3984b456b9)
- FIGTREE-LICENSE.txt (text-45558612bd)
- GEIST-LICENSE.txt (text-6ccc431587)
- INTER-OFL.txt (text-90c3c482b3)
- JETBRAINS-MONO-OFL.txt (text-c878350914)
- PAPER-MONO-OFL.txt (text-09fb951924)

Fonts a library brings (Rune's, KaTeX's) are under that library above.
