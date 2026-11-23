import { useCallback, useEffect, useState } from "react";
import type { CSSProperties } from "react";
import type { CaseSummary, ExpectOptionsResponse, PreviewResponse, ProblemDraft } from "./api";
import {
  fetchCaseDraft,
  fetchCases,
  fetchExpectOptions,
  importSgf,
  previewDraft,
  saveFixtureCase,
} from "./api";

type Tool = "black" | "white" | "erase" | "target" | "toggle_fixed" | "move_point";

function defaultDraft(): ProblemDraft {
  return {
    size: 3,
    black: [[1, 0]],
    white: [[0, 0]],
    fixed: [],
    to_play: "B",
    target: [0, 0],
    move_points: [[0, 1]],
    max_region_points: 400,
    expect_load: "ok",
    expect_validate: "ok",
    expect_life: "Dead",
    note: "",
  };
}

function hasStone(d: ProblemDraft, x: number, y: number): boolean {
  return (
    d.black.some(([bx, by]) => bx === x && by === y) ||
    d.white.some(([wx, wy]) => wx === x && wy === y)
  );
}

function isFixed(d: ProblemDraft, x: number, y: number): boolean {
  return d.fixed.some(([fx, fy]) => fx === x && fy === y);
}

function applyTool(
  d: ProblemDraft,
  x: number,
  y: number,
  tool: Tool
): ProblemDraft {
  const remove = (arr: [number, number][], px: number, py: number) =>
    arr.filter(([a, b]) => !(a === px && b === py));

  if (tool === "move_point") {
    const current = d.move_points ?? [];
    const remaining = remove(current, x, y);
    return { ...d, move_points: remaining.length === current.length ? [...current, [x, y]] : remaining };
  }

  let black = d.black;
  let white = d.white;
  let fixed = d.fixed;
  let target = d.target;

  if (tool === "erase") {
    black = remove(black, x, y);
    white = remove(white, x, y);
    fixed = remove(fixed, x, y);
    if (target[0] === x && target[1] === y) {
      const t = [...black, ...white][0];
      if (t) target = [t[0], t[1]];
    }
    return { ...d, black, white, fixed, target };
  }

  if (tool === "target") {
    if (!hasStone({ ...d, black, white, fixed, target }, x, y)) return d;
    return { ...d, target: [x, y] };
  }

  if (tool === "toggle_fixed") {
    if (!hasStone(d, x, y)) return d;
    if (isFixed(d, x, y)) {
      fixed = remove(fixed, x, y);
    } else {
      fixed = [...fixed, [x, y] as [number, number]];
    }
    return { ...d, fixed };
  }

  fixed = remove(fixed, x, y);
  black = remove(black, x, y);
  white = remove(white, x, y);

  if (tool === "black") {
    black = [...black, [x, y] as [number, number]];
  } else if (tool === "white") {
    white = [...white, [x, y] as [number, number]];
  }

  if (!hasStone({ ...d, black, white, fixed, target }, target[0], target[1])) {
    const t = [...black, ...white][0];
    if (t) target = [t[0], t[1]];
  }

  return { ...d, black, white, fixed, target };
}

export function FixtureEditor() {
  const [draft, setDraft] = useState<ProblemDraft>(defaultDraft);
  const [tool, setTool] = useState<Tool>("black");
  const [slug, setSlug] = useState("");
  const [preview, setPreview] = useState<PreviewResponse | null>(null);
  const [previewErr, setPreviewErr] = useState<string | null>(null);
  const [saveMsg, setSaveMsg] = useState<string | null>(null);
  const [cases, setCases] = useState<CaseSummary[]>([]);
  const [loadSlug, setLoadSlug] = useState("");
  const [opts, setOpts] = useState<ExpectOptionsResponse | null>(null);
  const [sgfInput, setSgfInput] = useState("");
  const [sgfError, setSgfError] = useState<string | null>(null);

  useEffect(() => {
    fetchExpectOptions()
      .then(setOpts)
      .catch(() => setOpts(null));
    fetchCases()
      .then(setCases)
      .catch(() => setCases([]));
  }, []);

  const runPreview = useCallback(async () => {
    setPreviewErr(null);
    setPreview(null);
    try {
      const p = await previewDraft(draft);
      setPreview(p);
    } catch (e) {
      setPreviewErr(e instanceof Error ? e.message : String(e));
    }
  }, [draft]);

  const onCell = (x: number, y: number) => {
    setDraft((d) => applyTool(d, x, y, tool));
    setPreview(null);
  };

  const changeSize = (size: number) => {
    setDraft((d) => {
      const inb = (xy: [number, number]) => xy[0] < size && xy[1] < size;
      const black = d.black.filter(inb);
      const white = d.white.filter(inb);
      const fixed = d.fixed.filter(inb);
      let target = d.target;
      if (!inb(target)) {
        const t = [...black, ...white][0];
        target = t ? [t[0], t[1]] : [0, 0];
      }
      return {
        ...d,
        size,
        black,
        white,
        fixed,
        target,
        move_points: d.move_points?.filter(inb),
      };
    });
    setPreview(null);
  };

  const loadSgf = async () => {
    setSgfError(null);
    try {
      const imported = await importSgf(sgfInput, draft.max_region_points);
      setDraft(imported);
      setSlug("");
      setPreview(null);
      setPreviewErr(null);
      setSaveMsg(null);
      setTool("move_point");
    } catch (e) {
      setSgfError(e instanceof Error ? e.message : String(e));
    }
  };

  const loadCase = async () => {
    if (!loadSlug) return;
    setSaveMsg(null);
    try {
      const d = await fetchCaseDraft(loadSlug);
      setDraft(d);
      setSlug(loadSlug);
      setPreview(null);
      setPreviewErr(null);
    } catch (e) {
      setSaveMsg(e instanceof Error ? e.message : String(e));
    }
  };

  const save = async () => {
    setSaveMsg(null);
    if (!validSlug(slug)) {
      setSaveMsg("slug は小文字英数字とアンダースコアのみ");
      return;
    }
    try {
      await saveFixtureCase(slug, draft);
      setSaveMsg(`保存しました: cases/${slug}/`);
      const list = await fetchCases();
      setCases(list);
    } catch (e) {
      setSaveMsg(e instanceof Error ? e.message : String(e));
    }
  };

  const sz = draft.size;

  return (
    <div className="editor-wrap">
      <div className="editor-top">
        <h2>Fixture editor</h2>
        <p className="muted small">
          保存: <code>TSUMEGO_ALLOW_FIXTURE_WRITE=1 cargo run -p tsumego_web</code>
        </p>
        <div className="row flex gap">
          <label>
            既存読込{" "}
            <select
              value={loadSlug}
              onChange={(e) => setLoadSlug(e.target.value)}
            >
              <option value="">—</option>
              {cases.map((c) => (
                <option key={c.slug} value={c.slug}>
                  {c.slug}
                </option>
              ))}
            </select>
          </label>
          <button type="button" onClick={loadCase} disabled={!loadSlug}>
            読み込み
          </button>
        </div>
      </div>

      <div className="editor-grid-layout">
        <div className="editor-panel">
          <h4>盤</h4>
          <div className="tool-row">
            {(
              [
                ["black", "黒"],
                ["white", "白"],
                ["erase", "消す"],
                ["target", "TR"],
                ["toggle_fixed", "MA固定"],
                ["move_point", "着手点 (XQ)"],
              ] as const
            ).map(([t, label]) => (
              <button
                key={t}
                type="button"
                className={tool === t ? "tool active" : "tool"}
                onClick={() => setTool(t)}
              >
                {label}
              </button>
            ))}
          </div>
          <label className="row">
            サイズ{" "}
            <select
              value={sz}
              onChange={(e) => changeSize(Number(e.target.value))}
            >
              {Array.from({ length: 19 }, (_, i) => i + 1).map((n) => (
                <option key={n} value={n}>
                  {n}
                </option>
              ))}
            </select>
          </label>
          <label className="row">
            手番{" "}
            <select
              value={draft.to_play}
              onChange={(e) =>
                setDraft((d) => ({ ...d, to_play: e.target.value }))
              }
            >
              <option value="B">B</option>
              <option value="W">W</option>
            </select>
          </label>
          <p className="muted small">
            {draft.move_points ? `着手点 ${draft.move_points.length} 箇所` : "着手点未指定（旧ソルバ）"}
          </p>
          <div className="go-board-scroll" role="region" aria-label="碁盤" tabIndex={0}>
            <div
              className="go-board"
              style={
                {
                  "--gb-n": sz,
                  "--gb-step": "34px",
                  "--gb-pad": "22px",
                } as CSSProperties
              }
            >
              <div className="go-board__grid" aria-hidden />
              <div className="go-board__points">
                {Array.from({ length: sz * sz }, (_, i) => {
                  const x = i % sz;
                  const y = Math.floor(i / sz);
                  const b = draft.black.some(([bx, by]) => bx === x && by === y);
                  const w = draft.white.some(([wx, wy]) => wx === x && wy === y);
                  const f = isFixed(draft, x, y);
                  const tr = draft.target[0] === x && draft.target[1] === y;
                  const inDomain = draft.move_points?.some(([px, py]) => px === x && py === y) ?? false;
                  return (
                    <button
                      key={i}
                      type="button"
                      className={
                        "go-intersection" + (tr ? " go-intersection--target" : "")
                      }
                      style={
                        {
                          "--gx": x,
                          "--gy": y,
                        } as CSSProperties
                      }
                      title={`${x},${y}`}
                      aria-label={`${String.fromCharCode(97 + x, 97 + y)}${inDomain ? " 着手点" : ""}`}
                      aria-pressed={tool === "move_point" ? inDomain : undefined}
                      onClick={() => onCell(x, y)}
                    >
                      {b ? (
                        <span
                          className={
                            "go-stone go-stone--black" +
                            (f ? " go-stone--fixed" : "")
                          }
                        />
                      ) : null}
                      {w ? (
                        <span
                          className={
                            "go-stone go-stone--white" +
                            (f ? " go-stone--fixed" : "")
                          }
                        />
                      ) : null}
                      {tr ? <span className="go-target-mark" aria-hidden /> : null}
                      {inDomain ? <span className="go-move-point-mark" aria-hidden /> : null}
                    </button>
                  );
                })}
              </div>
            </div>
          </div>
        </div>

        <div className="editor-panel">
          <label htmlFor="import-sgf">SGF を貼り付け</label>
          <textarea
            id="import-sgf"
            className="sgf-ta"
            value={sgfInput}
            onChange={(e) => setSgfInput(e.target.value)}
            rows={3}
          />
          <button type="button" onClick={loadSgf} disabled={!sgfInput.trim()}>
            SGF から読み込み
          </button>
          {sgfError && <p className="ng">{sgfError}</p>}
          <h4>生成 SGF（プレビュー）</h4>
          <button type="button" onClick={runPreview}>
            サーバでプレビュー
          </button>
          {previewErr && <p className="ng">{previewErr}</p>}
          {preview && (
            <div className="preview-block">
              <div className="row">
                load: <b>{preview.actual_load}</b> validate:{" "}
                <b>{preview.actual_validate}</b> life: <b>{preview.actual_life}</b>
              </div>
              <textarea
                className="sgf-ta"
                readOnly
                value={preview.generated_sgf ?? ""}
                rows={4}
              />
              {preview.board_text ? (
                <pre className="mono small-board">{preview.board_text}</pre>
              ) : null}
            </div>
          )}
        </div>

        <div className="editor-panel">
          <h4>case.toml / 保存</h4>
          <label className="row block">
            max_region_points{" "}
            <input
              type="number"
              min={1}
              value={draft.max_region_points}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  max_region_points: Number(e.target.value) || 1,
                }))
              }
            />
          </label>
          <label className="row block">
            expect.load{" "}
            <select
              value={draft.expect_load}
              onChange={(e) =>
                setDraft((d) => ({ ...d, expect_load: e.target.value }))
              }
            >
              {(opts?.load_tags ?? ["ok", "SgfParse"]).map((t) => (
                <option key={t} value={t}>
                  {t}
                </option>
              ))}
            </select>
          </label>
          <label className="row block">
            expect.validate{" "}
            <select
              value={draft.expect_validate}
              onChange={(e) =>
                setDraft((d) => ({ ...d, expect_validate: e.target.value }))
              }
            >
              {(opts?.validate_tags ?? ["ok", "TargetMissing"]).map((t) => (
                <option key={t} value={t}>
                  {t}
                </option>
              ))}
            </select>
          </label>
          <label className="row block">
            expect.life{" "}
            <select
              value={draft.expect_life}
              onChange={(e) =>
                setDraft((d) => ({ ...d, expect_life: e.target.value }))
              }
            >
              {(opts?.life_tags ?? ["-", "Dead"]).map((t) => (
                <option key={t} value={t}>
                  {t}
                </option>
              ))}
            </select>
          </label>
          <label className="row block">
            note
            <input
              type="text"
              value={draft.note}
              onChange={(e) =>
                setDraft((d) => ({ ...d, note: e.target.value }))
              }
            />
          </label>
          <label className="row block">
            slug（ディレクトリ名）{" "}
            <input
              type="text"
              value={slug}
              onChange={(e) => setSlug(e.target.value)}
              placeholder="my_case_slug"
            />
          </label>
          <button type="button" onClick={save}>
            fixtures に保存（PUT）
          </button>
          {saveMsg && <p className="muted">{saveMsg}</p>}
        </div>
      </div>
    </div>
  );
}

function validSlug(s: string): boolean {
  return /^[a-z0-9_]+$/.test(s);
}
