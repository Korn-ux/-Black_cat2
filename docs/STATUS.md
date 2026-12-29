# ສະຖານະ Black Cat (17/11/2026)

ສະຫຼຸບ: code ຂອງທຸກ Phase ເກືອບຄົບ; ສິ່ງທີ່ຂາດຫຼາຍທີ່ສຸດແມ່ນ **ການລອງໃນແອັບແທ້** ແລະ **Phase 5 (ສຽງລາວ)**.
Test: Rust 108 ຜ່ານ, Vitest 27 ຜ່ານ, smoke test 9/9, CI ຂຽວ. Tool: 31.

## Black Cat ຢູ່ໃສແດ່

| ສິ່ງ | ບ່ອນ |
|---|---|
| Code (public) | https://github.com/Korn-ux/-Black_cat2 (branch `main`) |
| Installer + ອັບເດດ (public) | https://github.com/Korn-ux/-Black_cat2/releases |
| CI | https://github.com/Korn-ux/-Black_cat2/actions |
| Project ໃນເຄື່ອງ | `C:\Users\ASUS\Documents\Web_App\Black Cat` |
| Signing key (ຕ້ອງ backup, ຫ້າມ commit) | `C:\Users\ASUS\.tauri\black-cat.key` |
| ຂໍ້ມູນແອັບ (ຄວາມຈຳ, ບຸກຄະລິກ, ຕັ້ງຄ່າ) | `%APPDATA%\com.blackcat.app\` |
| ຄັງຂໍ້ມູນ | `Documents\Black Cat\` (ລົດຍົນ / ງານສ້າງສັນ / ບັນທຶກ) |

## ແຕ່ລະ Phase

| Phase | ສະຖານະ | ຍັງຂາດ |
|---|---|---|
| 0 ກຽມໂປຣເຈັກ | ✅ ຈົບ | i18n ເລື່ອນໄປກ່ອນແຈກກວ້າງ |
| 1 ຕົວລະຄອນ | ✅ ເກືອບຄົບ (ປະຕູ, ກ້າວຂາ, ຄິດ/ຟັງ, ປຸ່ມຂ້າງ) | ເຟຣມຍ່າງແທ້ (ຕ້ອງແຕ້ມ) |
| 2 ສະໝອງ | ✅ Gemini (ລອງແລ້ວ), Claude, OpenAI, Nous, OpenRouter, NVIDIA, Ollama, LM Studio | ລອງ Claude/GPT ດ້ວຍ key ແທ້ |
| 3 ມື (tool) | ✅ code ຄົບ (31 tool, ຂ່າວ RSS, ຄັງຂໍ້ມູນ, ໄຟລ໌, skill) | ລອງ 4 ຄຳສັ່ງໃນແອັບແທ້ |
| 4 ຕາ | ✅ code ຄົບ (plan_task, click_element, scroll, drag, ກັນປຸ່ມອັນຕະລາຍ) | ລອງ "ເປີດ Notepad ແລ້ວພິມ hello" |
| 5 ສຽງ | 🟡 ບາງສ່ວນ | ເວົ້າລາວ, ເອີ້ນ "Black Cat" ປຸກ, ແທລກໃນໂໝດໂທ |
| 6 ຄວາມຈຳ | ✅ code ຄົບ (ໝວດຄວາມຈຳ, ລຶບ 2 ລະດັບ) | ລອງປິດ-ເປີດແອັບແລ້ວຖາມຊື່ |
| 7 ໜ້າຕັ້ງຄ່າ | ✅ ຄົບຕາມແຜນ (10 ໝວດ, onboarding ແນະນຳ Gemini) | ໃຫ້ໝູ່ລອງຕັ້ງຄ່າເອງ |
| 8 ແຈກຍາຍ | ✅ ສ່ວນໃຫຍ່ (smoke test, CI, ອັບເດດອັດຕະໂນມັດ, v0.2.1) | ລອງອັບເດດ 0.1.0 → 0.2.1, code signing |

## ສິ່ງທີ່ເຈົ້າຂອງ project ຕ້ອງເຮັດ

1. Backup `C:\Users\ASUS\.tauri\black-cat.key` (OneDrive ຫຼື USB).
2. ລອງອັບເດດ: ຕິດຕັ້ງ `release\v0.1.0\Black Cat_0.1.0_x64-setup.exe`, ລໍ 15 ວິ, ກົດອັບເດດ.
3. ລອງຄຳສັ່ງຂອງ Phase 3, 4, 6 ໃນແອັບແທ້.

## ວຽກພັດທະນາຕໍ່ໄປ

1. Phase 5 ສຽງລາວ (ສຳຄັນສຸດ).
2. Release ຕໍ່ໄປ ລວມການແກ້ Claude/GPT (commit `8c983c2`).
3. ປ່ຽນ model ໄວໆຈາກກ່ອງລົມ, i18n, code signing, ອັບເກຣດ actions ຂອງ CI, ແຍກໄຟລ໌ທີ່ຍາວເກີນ 500 ແຖວ.

## ຂໍ້ຈຳກັດທີ່ຮູ້ແລ້ວ

- Model ນ້ອຍໃນເຄື່ອງຂຽນລາວບໍ່ດີ; ໃຊ້ Gemini (`gemini-3-flash-preview`) ເປັນຫຼັກ.
- Chrome/Edge ຕ້ອງເປີດ `chrome://accessibility` ກ່ອນ Black Cat ຈຶ່ງອ່ານເນື້ອເວັບໄດ້.
