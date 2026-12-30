export type User = {
  id: string;
  email: string;
  admin: boolean;
  remaining?:number|null;
  balance: number;
  reserved: number;
};
export type Model = {
  id: string;
  name: string;
  capability: string;
  enabled: boolean;
  status?: string;
  customer_input?: number;
  customer_output?: number;
  output_ceiling?: number;
};
export type Chat = {
  id: string;
  title: string;
  busy: boolean;
};
export type Message = {
  id: string;
  role: string;
  content: string;
  status: string;
};
