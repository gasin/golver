export interface Version {
  golver_version: string;
  spec_version: string;
}

export async function fetchVersion(): Promise<Version> {
  const res = await fetch("/api/version", { cache: "no-store" });
  if (!res.ok) throw new Error(`GET /api/version failed: ${res.status}`);
  return res.json();
}

export interface CaseSummary {
  id: number;
  slug: string;
  file: string;
  expected_load: string;
  expected_validate: string;
  expected_life: string;
  note: string;
}

export interface CaseDetail extends CaseSummary {
  actual_load: string;
  actual_validate: string;
  actual_life: string;
  board_text: string | null;
}

export interface ProblemDraft {
  size: number;
  black: [number, number][];
  white: [number, number][];
  fixed: [number, number][];
  to_play: string;
  target: [number, number];
  move_points?: [number, number][];
  expect_load: string;
  expect_validate: string;
  expect_life: string;
  note: string;
}

export interface PreviewResponse {
  actual_load: string;
  actual_validate: string;
  actual_life: string;
  board_text?: string;
  generated_sgf?: string;
}

export interface ExpectOptionsResponse {
  load_tags: string[];
  validate_tags: string[];
  life_tags: string[];
}

export async function fetchCases(): Promise<CaseSummary[]> {
  const res = await fetch("/api/cases");
  if (!res.ok) {
    throw new Error(`GET /api/cases failed: ${res.status}`);
  }
  return res.json() as Promise<CaseSummary[]>;
}

export async function fetchCaseDetail(id: number): Promise<CaseDetail> {
  const res = await fetch(`/api/cases/${id}`);
  if (!res.ok) {
    throw new Error(`GET /api/cases/${id} failed: ${res.status}`);
  }
  return res.json() as Promise<CaseDetail>;
}

export async function fetchCaseDraft(slug: string): Promise<ProblemDraft> {
  const res = await fetch(`/api/cases/draft/${encodeURIComponent(slug)}`);
  if (!res.ok) {
    const t = await res.text();
    throw new Error(t || `GET draft failed: ${res.status}`);
  }
  return res.json() as Promise<ProblemDraft>;
}

export async function previewDraft(draft: ProblemDraft, signal: AbortSignal): Promise<PreviewResponse> {
  const res = await fetch("/api/preview-draft", {
    signal,
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(draft),
  });
  if (!res.ok) {
    const t = await res.text();
    throw new Error(t || `preview failed: ${res.status}`);
  }
  return res.json() as Promise<PreviewResponse>;
}

export async function importSgf(sgf: string): Promise<ProblemDraft> {
  const res = await fetch("/api/import-sgf", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ sgf }),
  });
  if (!res.ok) throw new Error(await res.text());
  return res.json() as Promise<ProblemDraft>;
}

export async function fetchExpectOptions(): Promise<ExpectOptionsResponse> {
  const res = await fetch("/api/expect-options");
  if (!res.ok) {
    throw new Error(`expect-options failed: ${res.status}`);
  }
  return res.json() as Promise<ExpectOptionsResponse>;
}

export async function saveFixtureCase(
  slug: string,
  draft: ProblemDraft
): Promise<void> {
  const res = await fetch(`/api/fixtures/cases/${encodeURIComponent(slug)}`, {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(draft),
  });
  if (!res.ok) {
    const t = await res.text();
    throw new Error(t || `save failed: ${res.status}`);
  }
}
