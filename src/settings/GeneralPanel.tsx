import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { getVersion } from "@tauri-apps/api/app";
import { appSettings, type Appearance } from "./api";
import { findUpdate, installUpdate } from "./update";
import { Group, Row } from "./Group";

export function GeneralPanel({ onRestartOnboarding }: { onRestartOnboarding: () => void }) {
  const [autostart, setAutostart] = useState(false);
  const [quiet, setQuiet] = useState(false);
  const [showPlayer, setShowPlayer] = useState(true);
  const [status, setStatus] = useState<string | null>(null);
  const [version, setVersion] = useState("");
  const [checking, setChecking] = useState(false);

  useEffect(() => {
    appSettings.autostart().then(setAutostart).catch(() => {});
    getVersion().then(setVersion).catch(() => {});
    appSettings.general().then((g) => {
      setQuiet(g.quiet);
      setShowPlayer(g.show_player);
    });
    // The tray and player × button can switch these too.
    const off = listen<Appearance>("appearance-changed", (e) => {
      setQuiet(e.payload.quiet);
      setShowPlayer(e.payload.show_player);
    });
    return () => {
      off.then((f) => f());
    };
  }, []);

  async function toggleAutostart(on: boolean) {
    try {
      await appSettings.setAutostart(on);
      setAutostart(on);
      setStatus(on ? "ລາວຈະມາພ້ອມ Windows ✓" : "ປິດການເລີ່ມພ້ອມ Windows ແລ້ວ");
    } catch (err) {
      setStatus(`ປ່ຽນບໍ່ໄດ້: ${String(err)}`);
    }
  }

  async function checkNow() {
    setChecking(true);
    setStatus("ກຳລັງກວດ…");
    const u = await findUpdate();
    setChecking(false);
    if (!u) {
      setStatus("ໃຊ້ເວີຊັນລ່າສຸດຢູ່ແລ້ວ ✓");
      return;
    }
    setStatus(`ພົບເວີຊັນ ${u.version}. ກຳລັງດາວໂຫຼດ… ແອັບຈະປິດເພື່ອຕິດຕັ້ງ`);
    try {
      await installUpdate(u, (p) => p != null && setStatus(`ກຳລັງດາວໂຫຼດ ${p}%… ແອັບຈະປິດເພື່ອຕິດຕັ້ງ`));
    } catch (e) {
      setStatus(`ອັບເດດບໍ່ສຳເລັດ: ${String(e)}`);
    }
  }

  async function toggleQuiet(on: boolean) {
    await appSettings.setQuiet(on);
    setQuiet(on);
  }

  async function toggleShowPlayer(on: boolean) {
    await appSettings.setShowPlayer(on);
    setShowPlayer(on);
  }

  return (
    <div className="settings">
      <div className="settings-head">
        <strong>ທົ່ວໄປ</strong>
      </div>

      <Group title="ການເລີ່ມຕົ້ນ">
        <Row label="ເປີດ Black Cat ພ້ອມ Windows">
          <input type="checkbox" checked={autostart} onChange={(e) => toggleAutostart(e.target.checked)} />
        </Row>
        <Row label="ໂໝດງຽບ" hint="ບໍ່ອ່ານອອກສຽງ ແລະ ນັ່ງຢູ່ບ່ອນດຽວ. ສະຫຼັບໄດ້ໃນເມນູ tray.">
          <input type="checkbox" checked={quiet} onChange={(e) => toggleQuiet(e.target.checked)} />
        </Row>
        <Row label="ສະແດງແທັກຟັງເພງ" hint="ສະແດງກາດເພງທີ່ກຳລັງຫຼິ້ນ; ຖ້າປິດໄວ້ຈະບໍ່ຂຶ້ນອີກຈົນກວ່າຈະເປີດໃໝ່ (ເປີດ/ປິດໄດ້ໃນ tray ນຳ).">
          <input type="checkbox" checked={showPlayer} onChange={(e) => toggleShowPlayer(e.target.checked)} />
        </Row>
      </Group>

      <Group title="ອັບເດດ">
        <Row div label={version ? `ເວີຊັນ ${version}` : "ເວີຊັນ"} hint="ແອັບກວດເອງຫຼັງເປີດ 15 ວິ, ແລະ ຖາມກ່ອນຕິດຕັ້ງສະເໝີ.">
          <button type="button" className="secondary" onClick={checkNow} disabled={checking}>
            {checking ? "…" : "ກວດອັບເດດ"}
          </button>
        </Row>
        {status && (
          <p className="n-sub" role="status">
            {status}
          </p>
        )}
      </Group>

      <Group title="ຂໍ້ມູນ">
        <Row label="ເກັບຢູ່ໃນເຄື່ອງນີ້" hint="API key ເກັບໃນ Windows Credential Manager, ບໍ່ຢູ່ໃນໄຟລ໌ຕັ້ງຄ່າ." />
        <Row div label="ຕັ້ງຄ່າຄັ້ງທຳອິດໃໝ່" hint="ເປີດຂັ້ນຕອນຕ້ອນຮັບ 3 ຂັ້ນອີກຄັ້ງ.">
          <button type="button" className="secondary" onClick={onRestartOnboarding}>
            ເລີ່ມໃໝ່
          </button>
        </Row>
      </Group>
    </div>
  );
}
