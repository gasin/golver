import { useEffect, useState } from "react";
import { fetchVersion, type Version } from "./api";
import { BrowserRouter, Link, Route, Routes } from "react-router-dom";
import { CasesViewer } from "./CasesViewer";
import { FixtureEditor } from "./FixtureEditor";

export function App() {
  const [version, setVersion] = useState<Version>();
  useEffect(() => {
    fetchVersion().then(setVersion).catch(() => setVersion(undefined));
  }, []);

  return (
    <BrowserRouter>
      <nav className="topnav">
        <Link to="/">Fixture 一覧</Link>
        {" · "}
        <Link to="/editor">エディタ</Link>
        {version && (
          <small className="solver-version">
            Golver {version.golver_version} · tsumego-spec {version.spec_version}
          </small>
        )}
      </nav>
      <Routes>
        <Route path="/" element={<CasesViewer />} />
        <Route path="/editor" element={<FixtureEditor />} />
      </Routes>
    </BrowserRouter>
  );
}
