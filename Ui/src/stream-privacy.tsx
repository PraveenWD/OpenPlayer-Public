import {useEffect,useRef,useState} from 'react'
import {Icon} from './icons'
import {send,useHost} from './native'

export function StreamPrivacy({changing,toggle}:{changing:boolean;toggle:(enabled:boolean)=>void}){
  const proxy=useHost('streamProxy')
  const [editing,edit]=useState(false)
  const only=!proxy||!!proxy.only
  const opener=useRef<HTMLButtonElement>(null)
  function back(){
    edit(false)
    requestAnimationFrame(()=>opener.current?.focus())
  }
  if(editing)return <ProxySettings back={back}/>
  return <>
    <div className="setting-item">
      <button className="setting-row stream-security" ref={opener} disabled={changing||!proxy} onClick={()=>edit(true)}>
        <span>HTTPS proxy</span><span>{proxy?.ready?'Saved':'Set up'}<Icon name="right" size={16}/></span>
      </button>
    </div>
    {proxy?.error&&<p role="alert">{proxy.error}</p>}
    <div className="setting-item">
      <button className="setting-row stream-lock" role="switch" aria-checked={only} aria-describedby="stream-policy"
        disabled={changing||!proxy} onClick={()=>toggle(!only)}>
        <span>Proxy only</span><span aria-hidden="true" className={'toggle'+(only?' on':'')}><i/></span>
      </button>
      <p id="stream-policy">{only?'Blocks all direct torrent connections.':'Direct torrents ask for permission each time.'}</p>
    </div>
  </>
}

function ProxySettings({back}:{back:()=>void}){
  const proxy=useHost('streamProxy')
  const [address,type]=useState('')
  const [pending,saving]=useState(false)
  const name=useRef<HTMLInputElement>(null)
  const secret=useRef<HTMLInputElement>(null)
  const endpoint=useRef<HTMLInputElement>(null)
  const previous=useRef(proxy)
  const valid=(()=>{
    try{
      const url=new URL(address.trim())
      return url.protocol==='https:'&&url.hostname.includes('.')&&url.pathname==='/'&&!url.search&&!url.hash&&!url.password&&!url.username&&!address.includes('@')
    }catch{return false}
  })()
  useEffect(()=>{if(document.body.dataset.remote==='true')endpoint.current?.focus()},[])
  useEffect(()=>{
    if(!pending||proxy===previous.current)return
    saving(false)
    if(!proxy?.error)back()
  },[proxy,pending,back])
  function save(remove=false){
    if(pending||!remove&&!valid)return
    previous.current=proxy
    saving(true)
    send('streamProxy',{address:remove?'':address.trim(),user:remove?'':name.current?.value||'',password:remove?'':secret.current?.value||''})
    if(secret.current)secret.current.value=''
  }
  return <form className="stream-proxy" autoComplete="off" onSubmit={e=>{e.preventDefault();save()}}>
    <h3>HTTPS proxy</h3>
    <p>Use a provider you trust. It can see your IP address and the servers you contact.</p>
    <label>Proxy address<input ref={endpoint} className="query" dir="ltr" autoCapitalize="none" autoCorrect="off" type="url"
      autoComplete="off" placeholder="https://proxy.example:443" spellCheck={false} maxLength={500} value={address}
      onChange={e=>type(e.currentTarget.value)}/></label>
    <label>Username <small>Optional</small><input className="query" autoComplete="off" autoCorrect="off" spellCheck={false} maxLength={256} ref={name}/></label>
    <label>Password <small>Optional</small><input type="password" className="query" autoComplete="new-password" maxLength={512} ref={secret}/></label>
    {proxy?.error&&<p role="alert">{proxy.error}</p>}
    <button className="cta light" type="submit" disabled={!valid||pending}>Save proxy</button>
    <button type="button" className="choice" onClick={back} disabled={pending}>Cancel</button>
    {proxy?.ready&&<button type="button" className="choice" disabled={pending} onClick={()=>save(true)}>Remove proxy</button>}
  </form>
}

export function TorrentConsent({cancel,allow,changing}:{changing:boolean;cancel:()=>void;allow:()=>void}){
  const stop=useRef<HTMLButtonElement>(null)
  const approve=useRef<HTMLButtonElement>(null)
  useEffect(()=>{
    stop.current?.focus()
    // Remote keys reach the document navigation handler before React's
    // button handlers. Handle only this pair, leaving Tab and Up free.
    function navigate(e:KeyboardEvent){
      const current=document.activeElement
      if(current!==stop.current&&current!==approve.current)return
      if(e.altKey||e.ctrlKey||e.metaKey||e.defaultPrevented)return
      if(e.key==='ArrowLeft'||e.key==='ArrowRight'){
        document.body.dataset.remote='true'
        e.preventDefault()
        if(e.key==='ArrowLeft')stop.current?.focus()
        else approve.current?.focus()
      }else if(e.key==='Enter'&&e.repeat)e.preventDefault()
    }
    window.addEventListener('keydown',navigate,true)
    return ()=>window.removeEventListener('keydown',navigate,true)
  },[])
  return <section className="stream-consent" role="region" aria-labelledby="permit-title" aria-describedby="permit-detail">
    <Icon name="lock" size={26}/>
    <h3 id="permit-title">Use this torrent without a proxy?</h3>
    <p id="permit-detail">Trackers, peers and DHT nodes can see your public IP and torrent ID. Only this session is allowed. Online stream artwork still requires a proxy.</p>
    <button className="cta light" ref={stop} data-stream-cancel onClick={cancel}>Cancel</button>
    <button className="cta secondary" ref={approve} disabled={changing} onClick={allow}>Allow once</button>
  </section>
}
