const BASE = import.meta.env.VITE_API_BASE_URL || 'http://localhost:8080'
let session = sessionStorage.getItem('threeapes_session') || ''
export function setSession(t: string) {
  session = t
  if (t) sessionStorage.setItem('threeapes_session', t)
  else sessionStorage.removeItem('threeapes_session')
}
export function hasSession() { return !!session }
export async function api<T = unknown>(path: string, options: RequestInit = {}, apiKey?: string): Promise<T> {
  const headers: Record<string, string> = { 'Content-Type': 'application/json', ...(options.headers as Record<string,string> || {}) }
  const bearer = apiKey || session
  if (bearer) headers.Authorization = `Bearer ${bearer}`
  const response = await fetch(`${BASE}${path}`, { ...options, headers })
  const content = await response.json().catch(() => ({}))
  if (!response.ok) throw new Error(content?.error?.message || `HTTP ${response.status}`)
  return content as T
}
export function post<T>(path: string, body: unknown, apiKey?: string): Promise<T> {
  return api<T>(path, { method: 'POST', body: JSON.stringify(body) }, apiKey)
}
export function put<T>(path: string, body: unknown): Promise<T> {
  return api<T>(path, { method: 'PUT', body: JSON.stringify(body) })
}
export async function streamChat(chatId: string, content: string, model: string, onToken: (text: string) => void): Promise<void> {
  const response = await fetch(`${BASE}/api/chats/${encodeURIComponent(chatId)}/messages`, {
    method: 'POST', headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${session}` },
    body: JSON.stringify({ content, model }),
  })
  if (!response.ok) {
    const body = await response.json().catch(() => ({}))
    throw new Error(body?.error?.message || `HTTP ${response.status}`)
  }
  if (!response.body) throw new Error('Streaming unavailable')
  const reader = response.body.getReader()
  const decoder = new TextDecoder()
  let pending = ''
  let done = false
  for (;;) {
    const { value, done: eof } = await reader.read()
    if (eof) break
    pending += decoder.decode(value, { stream: true }).replace(/\r\n/g, '\n')
    let cut: number
    while ((cut = pending.indexOf('\n\n')) !== -1) {
      const block = pending.slice(0, cut)
      pending = pending.slice(cut + 2)
      const event = block.split('\n').find(x => x.startsWith('event:'))?.slice(6).trim() || 'message'
      const data = block.split('\n').filter(x => x.startsWith('data:')).map(x => x.slice(5).trimStart()).join('\n')
      if (event === 'token') { const value = JSON.parse(data); onToken(value.text || '') }
      if (event === 'error') { throw new Error(JSON.parse(data).error || 'Inference interrupted') }
      if (event === 'done') done = true
    }
  }
  if (!done) throw new Error('Inference stream ended without final settlement')
}
export function unitsToUsd(n: number | null | undefined): string {return `$${((n || 0) / 1e9).toFixed(6)}`}
export function usdToUnits(text: string): number {
  if (!/^\d+(\.\d{1,9})?$/.test(text)) throw new Error('Enter USD amount with up to 9 decimal places')
  const [a,b=''] = text.split('.')
  const n = BigInt(a) * 1000000000n + BigInt((b + '000000000').slice(0,9))
  if (n > BigInt(Number.MAX_SAFE_INTEGER)) throw new Error('Amount too large for the web form')
  return Number(n)
}
