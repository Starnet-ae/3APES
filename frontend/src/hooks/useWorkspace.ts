import { useEffect, useRef, useState } from "react";
import type { FormEvent } from "react";
import { api, stream, SECURE, setToken } from "../api";
import type { User, Model, Chat, Message } from "../types";

// Workspace state and request lifecycle. Keep credentials in the transport layer.
export function useWorkspace() {
  const [user, setUser] = useState<User | null>(null);
  const [page, setPage] = useState("Chat");
  const [models, setModels] = useState<Model[]>([]);
  const [model, setModel] = useState("");
  const [chats, setChats] = useState<Chat[]>([]);
  const [chat, setChat] = useState("");
  const [messages, setMessages] = useState<Message[]>([]);
  const [prompt, setPrompt] = useState("");
  const [pending, setPending] = useState(false);
  const [draft, setDraft] = useState("");
  const [err, setErr] = useState("");
  const abort = useRef<AbortController | null>(null);
  const selected = useRef("");
  const authGeneration = useRef(0);
  const messageEnd = useRef<HTMLDivElement>(null);
  const fail = (e: unknown) =>
    setErr(e instanceof Error ? e.message : String(e));
  async function refreshUser() {
    setUser(await api<User>("/api/session"));
  }
  async function loadModels() {
    const v = await api<{ data: Model[] }>("/api/models");
    setModels(v.data);
    setModel((old) =>
      v.data.some((m) => m.id === old && m.enabled && m.capability === "chat")
        ? old
        : v.data.find((m) => m.enabled && m.capability === "chat")?.id || "",
    );
  }
  async function loadChats() {
    setChats(await api<Chat[]>("/api/chats"));
  }
  async function select(c: string) {
    selected.current = c;
    setChat(c);
    setMessages([]);
    const m = await api<Message[]>(`/api/chats/${c}/messages`);
    if (selected.current === c) setMessages(m);
  }
  async function newChat() {
    const c = await api<Chat>("/api/chats", "POST", { title: "New chat" });
    await loadChats();
    await select(c.id);
    return c.id;
  }
  useEffect(() => {
    if (SECURE) refreshUser().catch(() => {});
  }, []);
  useEffect(() => {
    if (!user) return;
    loadChats().catch(fail);
    loadModels().catch(fail);
  }, [user?.id]);
  useEffect(() => {
    if (user && (page === "Models" || page === "Chat"))
      loadModels().catch(fail);
  }, [page, user?.id]);
  useEffect(() => {
    messageEnd.current?.scrollIntoView({ block: "end", behavior: "smooth" });
  }, [messages, draft]);
  async function send(e: FormEvent) {
    e.preventDefault();
    if (pending || !model || !prompt.trim()) return;
    setErr("");
    setPending(true);
    setDraft("");
    const controller = new AbortController();
    abort.current = controller;
    let c = chat;
    const text = prompt,
      g = authGeneration.current;
    try {
      if (!c) c = await newChat();
      if (g !== authGeneration.current) return;
      setPrompt("");
      setMessages((old) => [
        ...old,
        {
          id: crypto.randomUUID(),
          role: "user",
          content: text,
          status: "pending",
        },
      ]);
      await stream(
        `/api/chats/${c}/messages`,
        { model, content: text },
        (v) => {
          const token = v.choices?.[0]?.delta?.content;
          if (typeof token === "string" && g === authGeneration.current)
            setDraft((d) => d + token);
        },
        controller.signal,
      );
    } catch (e) {
      if (g === authGeneration.current)
        fail(
          controller.signal.aborted
            ? new Error(
                "Stopped. The server may retain a partial response and a reconciliation hold.",
              )
            : e,
        );
    } finally {
      if (g === authGeneration.current) {
        setPending(false);
        setDraft("");
        abort.current = null;
        if (c) await select(c).catch(fail);
        await Promise.all([loadChats(), refreshUser()]).catch(fail);
      }
    }
  }

  // Sidebar actions keep state changes in the workspace, not in presentational components.
  function navigate(nextPage: string) {
    setPage(nextPage);
    setErr("");
  }

  function createChat() {
    setPage("Chat");
    newChat().catch(fail);
  }

  function openChat(id: string) {
    setPage("Chat");
    select(id).catch(fail);
  }

  function renameChat(c: Chat) {
    const t = window.prompt("Chat title", c.title);
    if (t)
      api(`/api/chats/${c.id}`, "PATCH", { title: t })
        .then(loadChats)
        .catch(fail);
  }

  function deleteChat(c: Chat) {
    if (confirm("Delete this conversation?"))
      api(`/api/chats/${c.id}`, "DELETE")
        .then(() => {
          if (chat === c.id) {
            setChat("");
            selected.current = "";
            setMessages([]);
          }
          return loadChats();
        })
        .catch(fail);
  }

  function logout() {
    authGeneration.current++;
    abort.current?.abort();
    api("/api/logout", "POST")
      .catch(() => {})
      .finally(() => {
        setToken("");
        setUser(null);
        setChat("");
        selected.current = "";
        setPrompt("");setDraft("");setErr("");setModel("");
        setChats([]);
        setMessages([]);
        setModels([]);
        setPage("Chat");
      });
  }

  function stop() {
    abort.current?.abort();
  }

  return {
    user,
    page,
    models,
    model,
    setModel,
    chats,
    chat,
    messages,
    prompt,
    setPrompt,
    pending,
    draft,
    err,
    setErr,
    messageEnd,
    fail,
    refreshUser,
    loadModels,
    send,
    navigate,
    createChat,
    openChat,
    renameChat,
    deleteChat,
    logout,
    stop,
  };
}

export type Workspace = ReturnType<typeof useWorkspace>;
