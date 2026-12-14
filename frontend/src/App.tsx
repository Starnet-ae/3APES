import { useWorkspace } from "./hooks/useWorkspace";
import Sidebar from "./components/Sidebar";
import Header from "./components/Header";
import Auth from "./pages/Auth";
import ChatPage from "./pages/Chat";
import Models from "./pages/Models";
import Keys from "./pages/Keys";
import Playground from "./pages/Playground";
import Usage from "./pages/Usage";
import Admin from "./pages/Admin";
import Docs from "./pages/Docs";
import Settings from "./pages/Settings";

// Application composition. Domain behavior lives in the workspace hook and pages.
export default function App() {
  const w = useWorkspace();
  const { user, page, err, setErr, fail, models, refreshUser } = w;
  if (!user) return <Auth onLogin={refreshUser} />;

  return (
    <div className="workspace">
      <Sidebar {...w} user={user} />
      <main>
        <Header {...w} />
        {err && (
          <div className="notice error" role="alert">
            {err}
            <button onClick={() => setErr("")}>Dismiss</button>
          </div>
        )}
        {page === "Chat" ? (
          <ChatPage {...w} />
        ) : (
          <section className="content">
            {page === "Models" && <Models {...w} />}
            {page === "API Keys" && <Keys fail={fail} />}
            {page === "Playground" && (
              <Playground models={models} fail={fail} refreshed={refreshUser} />
            )}
            {page === "Usage" && <Usage fail={fail} />}
            {page === "Admin" && user.admin && (
              <Admin fail={fail} refreshed={refreshUser} />
            )}
            {page === "Docs" && <Docs />}
            {page === "Settings" && <Settings user={user} fail={fail} />}
          </section>
        )}
      </main>
    </div>
  );
}
