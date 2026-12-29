import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

interface Skill {
  id: string;
  name: string;
  description: string;
  enabled: boolean;
}

/** Settings → Skills: what she knows how to do, installed by the user. */
export function SkillsPanel() {
  const [list, setList] = useState<Skill[]>([]);
  const [status, setStatus] = useState<string | null>(null);

  const load = () => invoke<Skill[]>("skills_list").then(setList).catch(() => setList([]));
  useEffect(() => {
    load();
  }, []);

  async function install(file: boolean) {
    try {
      const id = await invoke<string | null>("skills_install", { file });
      if (id) {
        setStatus(`ຕິດຕັ້ງ “${id}” ແລ້ວ ✓`);
        load();
      }
    } catch (e) {
      setStatus(`ຕິດຕັ້ງບໍ່ໄດ້: ${String(e)}`);
    }
  }

  async function toggle(s: Skill, on: boolean) {
    await invoke("skills_set_enabled", { id: s.id, enabled: on });
    setList((l) => l.map((x) => (x.id === s.id ? { ...x, enabled: on } : x)));
  }

  async function remove(s: Skill) {
    try {
      await invoke("skills_remove", { id: s.id });
      setStatus(`ຍ້າຍ “${s.id}” ໄປຖັງຂີ້ເຫຍື້ອແລ້ວ`);
      load();
    } catch (e) {
      setStatus(`ລຶບບໍ່ໄດ້: ${String(e)}`);
    }
  }

  return (
    <div className="settings skills">
      <div className="settings-head">
        <strong>Skills</strong>
      </div>
      <div className="muted">
        Skill ແມ່ນໂຟນເດີທີ່ມີໄຟລ໌ SKILL.md (ຄຳແນະນຳວ່າຈະເຮັດວຽກໃດໜຶ່ງແນວໃດ). Black Cat ອ່ານມັນເມື່ອຄຳຂໍກົງກັບ skill ນັ້ນ.
        ຕິດຕັ້ງແຕ່ skill ທີ່ເຈົ້າໄວ້ໃຈ: ລາວຈະເຮັດຕາມມັນ.
      </div>

      {list.length === 0 ? (
        <div className="status">
          ຍັງບໍ່ມີ skill. ຕົວຢ່າງ SKILL.md:
          <pre className="skill-sample">{`---
name: youtube-dj
description: ເລືອກເພງໃນ YouTube ຕາມອາລົມ
---
1. ຖາມອາລົມ ຖ້າບໍ່ໄດ້ບອກ
2. ໃຊ້ open_website ກັບ youtube.com/results?search_query=…`}</pre>
        </div>
      ) : (
        <ul className="skill-list">
          {list.map((s) => (
            <li key={s.id}>
              <label className="check">
                <input type="checkbox" checked={s.enabled} onChange={(e) => toggle(s, e.target.checked)} aria-label={`ເປີດ ${s.name}`} />
                <span className="skill-text">
                  <span className="skill-name">{s.name}</span>
                  {s.description && <span className="muted">{s.description}</span>}
                </span>
              </label>
              <button type="button" className="text-btn" onClick={() => remove(s)}>
                ລຶບ
              </button>
            </li>
          ))}
        </ul>
      )}

      {status && <div className="status">{status}</div>}

      <div className="row">
        <button type="button" className="text-btn" onClick={() => invoke("skills_open_folder")}>
          ເປີດໂຟນເດີ skills
        </button>
        <span className="row">
          <button type="button" className="secondary" onClick={() => install(true)}>
            ຈາກໄຟລ໌ .md
          </button>
          <button type="button" className="primary" onClick={() => install(false)}>
            ຕິດຕັ້ງຈາກໂຟນເດີ
          </button>
        </span>
      </div>
    </div>
  );
}
