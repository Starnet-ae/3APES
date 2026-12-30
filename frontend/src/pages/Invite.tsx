import { useEffect, useState } from "react";
import { api } from "../api";
type State = {email:string|null; guest:string|null; used:number; allowance:number; enabled:boolean; issued?:{email:string;password:string}};
export default function Invite({fail}:{fail:(e:unknown)=>void}){
 const [v,set]=useState<State|null>(null),[limit,setLimit]=useState("20"),[busy,wait]=useState(false);
 const [credentials,show]=useState<State["issued"]>();
 async function load(action?:string){
  if(busy)return;
  if(action==="revoke"&&!confirm("Revoke this tester’s sessions and disable their login?"))return;
  const allowance=Number(limit);
  if((action==="issue"||action==="limit")&&(!limit.trim()||!Number.isInteger(allowance)||allowance<(action==="issue"?1:0)||allowance>10000))return fail("Enter a whole number up to 10,000.");
  wait(true);
  try{
   const data=action?await api<State>("/api/admin/beta","POST",{action,guest:v?.guest??null,allowance:action==="issue"||action==="limit"?allowance:undefined}):await api<State>("/api/admin/beta");
   if(data.issued||action==="revoke"||data.guest!==v?.guest)show(data.issued);
   set({...data,issued:undefined});setLimit(String(data.guest?data.allowance:20));
  }catch(e){fail(e)}finally{wait(false)}
 }
 useEffect(()=>{void load()},[]);
 return <><h3>Private beta</h3>
 <div className="panel">
 <h3>Qwen 2.5 7B · {v?(v.enabled?"Enabled":"Paused"):"Checking…"}</h3>
 <p>Phala charges the operator. Your admin account has no message quota. Use synthetic text only.</p>
 <div className="inline"><button disabled={busy||!v} onClick={()=>load(v?.enabled?"pause":"resume")}>{v?.enabled?"Pause new requests":"Resume Qwen"}</button><button disabled={busy} onClick={()=>load()}>Refresh</button></div>
 </div>
 <div className="panel"><h3>Tester access</h3>
 {v?.email?<p>{v.email} · {v.used} of {v.allowance} attempts used</p>:<p>One tester can join. Their chats stay separate from yours.</p>}
 <p>Each submitted inference attempt uses one credit, including unverified responses. Changing the total preserves usage.</p>
 <div className="inline"><label>Total attempts <input type="number" min={v?.guest?0:1} max={10000} value={limit} onChange={e=>setLimit(e.target.value)}/></label>
 <button className="primary" disabled={busy||!v} onClick={()=>load(v?.guest?"limit":"issue")}>{v?.guest?"Save allowance":"Create tester login"}</button>
 {v?.guest&&<button disabled={busy} onClick={()=>load("revoke")}>Revoke tester</button>}</div>
 {credentials&&<div className="notice" role="status"><p>Save this password now. Send the tester their login privately. No email was sent.</p>
 <pre style={{whiteSpace:"pre-wrap",overflowWrap:"anywhere"}}>{location.origin+"\n"+credentials.email+"\n"+credentials.password}</pre>
 <button onClick={()=>show(undefined)}>Hide credentials</button></div>}
 </div></>
}
