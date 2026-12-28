import Button from "./Button";
import { usd } from "../api";
import type { Workspace } from "../hooks/useWorkspace";
const sections = [
  "Chat",
  "Models",
  "API Keys",
  "Playground",
  "Usage",
  "Docs",
  "Settings",
] as const;
type Props = Pick<
  Workspace,
  | "pending"
  | "page"
  | "chats"
  | "chat"
  | "navigate"
  | "createChat"
  | "openChat"
  | "renameChat"
  | "deleteChat"
  | "logout"
> & { user: NonNullable<Workspace["user"]> };

export default function Sidebar({
  user,
  pending,
  page,
  chats,
  chat,
  navigate,
  createChat,
  openChat,
  renameChat,
  deleteChat,
  logout,
}: Props) {
  return (
    <aside>
      <div className="brand">
        3<span>apes</span>
        <sup>TEST</sup>
      </div>
      <button className="primary" disabled={pending} onClick={createChat}>
        ＋ New chat
      </button>
      <nav>
        {[...sections, ...(user.admin ? ["Admin"] : [])].map((p) => (
          <button
            className={page === p ? "active" : ""}
            key={p}
            disabled={pending && p !== page}
            onClick={() => navigate(p)}
          >
            {p}
          </button>
        ))}
      </nav>
      <div className="side-title">YOUR CHATS</div>
      <div className="chatlist">
        {chats.map((c) => (
          <div className="chatrow" key={c.id}>
            <button
              className={chat === c.id ? "active" : ""}
              disabled={pending}
              onClick={() => openChat(c.id)}
            >
              {c.title}
              {c.busy ? " •" : ""}
            </button>
            <button
              title="Rename"
              disabled={pending}
              onClick={() => renameChat(c)}
            >
              ✎
            </button>
            <button
              title="Delete"
              disabled={pending}
              onClick={() => deleteChat(c)}
            >
              ×
            </button>
          </div>
        ))}
      </div>
      <div className="wallet">
        <small>AVAILABLE CREDIT</small>
        <strong>{`$${((user.balance - user.reserved) / 1e9).toFixed(2)}`}</strong>
        <small>{usd(user.reserved)} reserved</small>
      </div>
      <div className="account">{user.email}</div>
      <Button disabled={pending} onClick={logout}>
        Sign out
      </Button>
    </aside>
  );
}
