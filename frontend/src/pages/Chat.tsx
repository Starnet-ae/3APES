import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import Button from "../components/Button";
import type { Workspace } from "../hooks/useWorkspace";

type Props = Pick<
  Workspace,
  | "messages"
  | "pending"
  | "draft"
  | "messageEnd"
  | "send"
  | "prompt"
  | "setPrompt"
  | "stop"
  | "model"
>;
export default function ChatPage(props: Props) {
  const {
    messages,
    pending,
    draft,
    messageEnd,
    send,
    prompt,
    setPrompt,
    stop,
    model,
  } = props;
  return (
    <>
      <div className="messages">
        {messages.length === 0 && !pending ? (
          <div className="welcome">
            <div className="symbol">
              3<span>apes</span>
            </div>
            <h1>What are we working on?</h1>
            <p>
              Choose a model and start a conversation. Acceptance testing only.
            </p>
          </div>
        ) : (
          messages.map((m) => (
            <article className={`message ${m.role}`} key={m.id}>
              <small>
                {m.role === "user" ? "YOU" : "3APES"}{" "}
                {m.status === "incomplete" ? " · Incomplete" : ""}
              </small>
              <Markdown
                remarkPlugins={[remarkGfm]}
                components={{
                  img: () => null,
                  a: ({ children }) => <span>{children}</span>,
                }}
              >
                {m.content || "…"}
              </Markdown>
            </article>
          ))
        )}
        {pending && (
          <article className="message assistant">
            <small>3APES · STREAMING</small>
            <Markdown
              remarkPlugins={[remarkGfm]}
              components={{
                img: () => null,
                a: ({ children }) => <span>{children}</span>,
              }}
            >
              {draft || "…"}
            </Markdown>
          </article>
        )}
        <div ref={messageEnd} />
      </div>
      <form className="composer" onSubmit={send}>
        <textarea
          aria-label="Message"
          placeholder="Write a message…"
          value={prompt}
          disabled={pending}
          onChange={(e) => setPrompt(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && !e.shiftKey) {
              e.preventDefault();
              e.currentTarget.form?.requestSubmit();
            }
          }}
        />
        <div>
          <small>No tools executed · Test build</small>
          {pending ? (
            <Button onClick={stop}>Stop</Button>
          ) : (
            <button className="primary" disabled={!model || !prompt.trim()}>
              Send ↑
            </button>
          )}
        </div>
      </form>
    </>
  );
}
