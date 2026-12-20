import { BrowserRouter, Link, Route, Routes } from "react-router-dom";
import { CasesViewer } from "./CasesViewer";
import { FixtureEditor } from "./FixtureEditor";

export function App() {
  return (
    <BrowserRouter>
      <nav className="topnav">
        <Link to="/">Fixture 一覧</Link>
        {" · "}
        <Link to="/editor">エディタ</Link>
      </nav>
      <Routes>
        <Route path="/" element={<CasesViewer />} />
        <Route path="/editor" element={<FixtureEditor />} />
      </Routes>
    </BrowserRouter>
  );
}
