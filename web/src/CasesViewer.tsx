import { useCallback, useEffect, useState } from "react";
import type { CaseDetail, CaseSummary } from "./api";
import { fetchCaseDetail, fetchCases } from "./api";

function matchClass(actual: string, expected: string): string {
  if (expected === "-") return "";
  return actual === expected ? "ok" : "ng";
}

export function CasesViewer() {
  const [list, setList] = useState<CaseSummary[]>([]);
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [detail, setDetail] = useState<CaseDetail | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loadingList, setLoadingList] = useState(true);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const cases = await fetchCases();
        if (cancelled) return;
        setList(cases);
        if (cases.length > 0) {
          setSelectedId(cases[0].id);
        }
      } catch (e) {
        if (!cancelled) {
          setError(e instanceof Error ? e.message : String(e));
        }
      } finally {
        if (!cancelled) setLoadingList(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  const loadDetail = useCallback(async (id: number) => {
    setError(null);
    try {
      const d = await fetchCaseDetail(id);
      setDetail(d);
    } catch (e) {
      setDetail(null);
      setError(e instanceof Error ? e.message : String(e));
    }
  }, []);

  useEffect(() => {
    if (selectedId === null) return;
    loadDetail(selectedId);
  }, [selectedId, loadDetail]);

  return (
    <div className="wrap">
      <div className="left">
        <h3>Fixture Cases</h3>
        {loadingList && <p className="muted">読み込み中…</p>}
        {error && !loadingList && <p className="ng">{error}</p>}
        {list.map((c) => (
          <button
            key={c.id}
            type="button"
            className={`case${selectedId === c.id ? " selected" : ""}`}
            onClick={() => setSelectedId(c.id)}
          >
            <div>
              <b>#{c.id}</b> <code>{c.slug}</code> {c.file}
            </div>
            <div className="row">
              exp: load={c.expected_load} validate={c.expected_validate} life=
              {c.expected_life}
            </div>
            {c.note ? <div className="row muted">{c.note}</div> : null}
          </button>
        ))}
      </div>
      <div className="right">
        <h3>Case Detail</h3>
        {!detail && selectedId !== null && !error && (
          <p className="muted">詳細を読み込み中…</p>
        )}
        {selectedId === null && <p>左のケースを選択してください。</p>}
        {detail && (
          <>
            <div className="row">
              <b>#{detail.id}</b> <code>{detail.slug}</code> {detail.file}
            </div>
            <div className="row">note: {detail.note || "-"}</div>
            <hr />
            <div className="row">
              expected load: <b>{detail.expected_load}</b> / actual load:{" "}
              <span className={matchClass(detail.actual_load, detail.expected_load)}>
                {detail.actual_load}
              </span>
            </div>
            <div className="row">
              expected validate: <b>{detail.expected_validate}</b> / actual validate:{" "}
              <span
                className={matchClass(detail.actual_validate, detail.expected_validate)}
              >
                {detail.actual_validate}
              </span>
            </div>
            <div className="row">
              expected life: <b>{detail.expected_life}</b>
            </div>
            <div className="row">
              actual life:{" "}
              <span className={matchClass(detail.actual_life, detail.expected_life)}>
                <b>{detail.actual_life}</b>
              </span>{" "}
              <span className="muted">（期待との一致）</span>
            </div>
            <div className="row">max_region_points: {detail.max_region_points}</div>
            <h4>Board</h4>
            <div className="mono">{detail.board_text ?? "(board unavailable)"}</div>
          </>
        )}
      </div>
    </div>
  );
}
