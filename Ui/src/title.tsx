import {LoadingRing} from './loading'
import {useEffect,useLayoutEffect,useRef,useState} from 'react'
import {usePopupAnchor,usePullToClose} from './motion'
import {MenuPages} from './menu-pages'
import {bindPoster} from './posters'
import {Icon,Tool} from './icons'
import {code,duration,send,summary,useHost,preference,type Video,type Details,type Portrait,type Stream,type StreamKind,type Streams,type Track} from './native'

const headings={audio:'Audio languages',subtitles:'Subtitles'}
const kinds:StreamKind[]=['audio','subtitles']

// Extract locally. No URL, tracking parameter or free-form title is sent to a host.
function titleId(text:string){
  const value=text.trim()
  const plain=/^(?:tt)?([0-9]{7,12})$/i.exec(value)
  const link=/^(?:https?:\/\/)?(?:(?:www|m)\.)?imdb\.com\/(?:[a-z]{2}(?:-[a-z]{2})?\/)?title\/tt([0-9]{7,12})\/?(?:[?#][^\s]*)?$/i.exec(value)
  const digits=plain?.[1]||link?.[1]
  return digits&&/[1-9]/.test(digits)?'tt'+digits:''
}

// Explicit correction is optional. It sends a public title identifier only.
// A blank input is never interpreted as an instruction to remove a match.
export function MatchTitle({item,close}:{item:Video;close:()=>void}){
  const [text,edit]=useState(item.metadataId||'')
  const settings=useHost('settings')
  const option=settings.flatMap(g=>g.settings).find(s=>s.key==='online')
  const online=preference('online')==='On'
  const value=text.trim()
  const id=titleId(value)
  const valid=!!id
  const apply=(value:string|null)=>{
    send('setMetadataId',{id:item.id,value})
    close()
  }
  return <form className="match-title" onSubmit={e=>{
    e.preventDefault()
    if(online&&valid)apply(id)
  }}>
    <strong dir="auto">{item.title}</strong>
    {online?<><p id="match-help">{item.episode==null?'Paste the movie’s IMDb ID or title link for its poster, story and credits.':'Paste the show’s IMDb ID or title link for all seasons.'}</p>
      <label htmlFor="match-id">IMDb title ID</label>
      <input className="query" id="match-id" data-primary spellCheck={false} value={text}
        autoCapitalize="none" autoComplete="off" autoCorrect="off" placeholder="tt0816692" maxLength={2048}
        aria-describedby="match-help match-status" aria-invalid={!!value&&!valid}
        onChange={e=>edit(e.currentTarget.value)}/>
      <p id="match-status" role="status">{value&&!valid?'Use an IMDb title link or 7 to 12 digits, with or without tt.':
        id?'Only '+id+' will be used for this lookup.':'Your video file and playback position stay unchanged.'}</p>
      <button type="submit" className="cta light" disabled={!valid}>{id&&id===item.metadataId?'Retry this ID':'Use this ID'}</button>
    </>:<>
      <p>Online title details uses movie names, years and IMDb IDs to find artwork and credits. Video files stay on this device.</p>
      {option?.values.includes('On')&&<button className="cta light" type="button"
        onClick={()=>send('setting',{key:'online',index:option.values.indexOf('On')})}>Turn on online title details</button>}
    </>}
    {!!item.metadataId&&<button className="choice" type="button" onClick={()=>apply(null)}>Use automatic matching</button>}
  </form>
}

export function useStreams(id:number) {
  const available=useHost('device')?.inspect
  const streams=useHost('streams')
  useEffect(()=>{
    if(!available)return
    send('inspect',{id})
    return ()=>send('inspect',{id:0})
  },[available,id])
  return available && streams?.id===id ? streams : null
}

function Badge({track}:{track:Partial<Stream>}){
  return <>{track.atmos&&<b className="format-tag">Dolby Atmos</b>}{track.file&&<b className="format-tag">File</b>}</>
}

type Choice=Partial<Stream>&Track
type Groups=Record<StreamKind,Choice[]>
const titles={audio:'Audio',subtitles:'Subtitles'}

// Details anchor one list to its language card. The live player opens
// both lists from the Audio & Subtitles control.
export function TrackPopup({groups,only,playback=false,close,choose,settings,addFile,waiting,retry}:{
  groups:Groups;only?:StreamKind;playback?:boolean;close:()=>void
  choose:(kind:StreamKind,id:number)=>void;settings?:(kind:StreamKind)=>void
  addFile?:()=>void;waiting?:boolean;retry?:()=>void
}){
  const dialog=useRef<HTMLElement>(null)
  usePopupAnchor(dialog,'Tracks')
  usePullToClose(dialog,close,playback?'.panel-header':'.language-tabs')
  // The title page keeps each list separate. A landscape player can
  // change both live tracks without switching tabs or pausing the movie.
  const [tab,setTab]=useState<StreamKind>('audio')
  const available=kinds.filter(kind=>groups[kind].length||settings||(!waiting&&addFile&&kind==='subtitles'))
  const current=only||(available.includes(tab)?tab:available[0])||'audio'
  const switchable=!only&&available.length>1
  const paired=playback&&switchable
  const columns=paired?available:[current]
  const label=only?titles[only]:'Audio & Subtitles'
  const empty=only?!groups[only].length:!groups.audio.length&&!groups.subtitles.length
  useLayoutEffect(()=>{
    const el=dialog.current!
    const origin=document.activeElement as HTMLElement|null
    if(playback)return ()=>origin?.focus({preventScroll:true})
    const anchor=origin?.matches('.language-card,[aria-label="Audio & Subtitles"]')?origin:
      document.querySelector<HTMLElement>(only?'.language-card[data-track-card="'+only+'"]':
        '.cinema-bar [aria-label="Audio & Subtitles"]')
    const place=()=>{
      const a=anchor?.getBoundingClientRect()
      const x=a?a.left+a.width/2:innerWidth/2
      const w=el.offsetWidth,h=el.offsetHeight
      const above=a&&innerHeight-a.bottom<h+24&&a.top>h+24
      const top=a?above?a.top-h-12:a.bottom+12:(innerHeight-h)/2
      const left=Math.max(12,Math.min(innerWidth-w-12,x-w/2))
      el.style.setProperty('--popup-left',left+'px')
      el.style.setProperty('--popup-top',Math.max(12,Math.min(innerHeight-h-12,top))+'px')
      el.style.setProperty('--tip',Math.min(w-24,Math.max(24,x-left))+'px')
      el.dataset.edge=!a||(!above&&top+h>innerHeight-12)?'none':above?'bottom':'top'
    }
    place()
    const observer=new ResizeObserver(place)
    observer.observe(el)
    window.addEventListener('resize',place)
    return ()=>{
      observer.disconnect()
      window.removeEventListener('resize',place)
      if(origin instanceof HTMLElement)origin.focus({preventScroll:true})
    }
  },[])
  useLayoutEffect(()=>{
    const column=dialog.current?.querySelector<HTMLElement>('[data-kind="'+current+'"]')
    const first=column?.querySelector<HTMLElement>('[aria-pressed=true]')||column?.querySelector<HTMLElement>('button:not(:disabled)')
    const target=first||dialog.current?.querySelector<HTMLElement>('.track-close')
    target?.focus({preventScroll:true})
    if(first&&column)column.scrollTop=Math.max(0,first.offsetTop-column.clientHeight/2)
  },[current,waiting,groups[current].length])
  const dismiss=<Tool name="close" label={'Close '+label} click={close} style="track-close" size={playback?21:17}/>
  return <div className={playback?'dimmer bottom-picker':'dimmer language-shade'} onClick={close}>
    <section className={'language-popup'+(paired?' live-tracks':'')+(playback?' panel track-sheet':'')} role="dialog" aria-modal="true"
      aria-label={label} ref={dialog} onClick={e=>e.stopPropagation()}>
      {playback&&<div className="panel-header"><h2>{label}</h2><MenuPages/>{dismiss}</div>}
      <div className="language-tabs">
        {switchable?available.map(kind=><button type="button" key={kind} onClick={()=>setTab(kind)}
          aria-pressed={current===kind}>{titles[kind]}</button>):<h3>{only||available.length?titles[current]:label}</h3>}
        {!playback&&<MenuPages/>}
      </div>
      {!playback&&dismiss}
      {waiting&&<div className="track-status" role="status"><LoadingRing/> {only?'Reading '+titles[only].toLowerCase()+'…':'Reading audio and subtitles…'}</div>}
      {!waiting&&retry&&empty&&<div className="track-status">
        <p>No tracks found.</p>
        <button className="track-settings" onClick={retry}>Check again</button></div>}
      {!waiting&&!!available.length&&<div className={playback?'language-body panel-content':'language-body'}>
        {columns.map(kind=><section key={kind} className={'language-column'+(kind===current?' chosen-column':'')}
          aria-label={titles[kind]} data-kind={kind}>
          {paired&&<h3>{titles[kind]}</h3>}
          {groups[kind].map(track=>
            <button className="language-choice" key={track.id} data-track={track.id} aria-pressed={track.selected}
              disabled={track.unsupported} onClick={()=>choose(kind,track.id)}>
              <span className="tick">{track.selected&&<Icon name="check" size={19}/>}</span>
              <span>{track.name}{track.unsupported?' · Unsupported':''}</span>
              <Badge track={track}/>
            </button>
          )}
          {settings&&<button className="track-settings" onClick={()=>settings(kind)}><Icon name="settings" size={16}/>{kind==='audio'?'Audio settings':'Subtitle settings'}</button>}
          {kind==='subtitles'&&addFile&&<button className="track-settings" onClick={addFile}><Icon name="add" size={17}/>Add subtitle file</button>}
        </section>)}
      </div>}
    </section>
  </div>
}

export function LanguageDialog({id,streams,only,close}:{id:number;streams:Streams|null;only?:StreamKind;close:()=>void}) {
  const device=useHost('device')
  const [expired,timeout]=useState(false)
  const [attempt,refresh]=useState(0)
  useEffect(()=>{
    timeout(false)
    if(streams)return
    const handle=window.setTimeout(()=>timeout(true),8500)
    return ()=>window.clearTimeout(handle)
  },[streams,attempt])
  const options=(kind:StreamKind):Choice[]=>{
    if(!streams)return []
    const list=streams[kind]
    if(!list.length)return []
    const selected=streams.selected[kind]
    const result:Choice[]=[{id:0,name:'Automatic',selected:!selected}]
    if(kind==='subtitles')result.push({id:-1,name:'Off',selected:selected===-1})
    const ids=(v:Stream)=>[v.name,!!v.file,!!v.atmos].join('|')
    const count=new Map<string,number>()
    const seen=new Map<string,number>()
    for(const entry of list)count.set(ids(entry),(count.get(ids(entry))||0)+1)
    for(const t of list){
      const key=ids(t)
      const n=(seen.get(key)||0)+1
      seen.set(key,n)
      result.push({...t,name:t.name+((count.get(key)||0)>1?' · '+n:''),selected:t.id===selected})
    }
    return result
  }
  return <TrackPopup groups={{
    audio:only==='subtitles'?[]:options('audio'),
    subtitles:only==='audio'?[]:options('subtitles')
  }} only={only} close={close}
    waiting={!streams&&!expired} retry={()=>{refresh(attempt+1);send('inspect',{id})}}
    addFile={only!=='audio'&&device?.subtitleFile?()=>send('titleSubtitle',{id}):undefined}
    choose={(kind,track)=>send('preferTrack',{id,kind,track})}/>
}

type TrackActions={streams:Streams|null;open:(kind:StreamKind)=>void}
export function LanguageBar({streams,open}:TrackActions){
  return <div className="language-cards inline-languages">
    {kinds.map(kind=><LanguageCard key={kind} kind={kind} streams={streams} open={open}/>)}
  </div>
}

function LanguageCard({streams,kind,open}:TrackActions&{kind:StreamKind}){
  const list=streams?.[kind]||[]
  const external=!!useHost('device')?.subtitleFile&&kind==='subtitles'
  const empty=!!streams&&!streams.audio.length&&!streams.subtitles.length
  const available=!streams||!!list.length||external||empty
  const selected=list.find(s=>s.id===streams?.selected[kind])
  const names=[...new Set(list.map(t=>t.name))].join(', ')
  const chosen=selected?.name||(streams?.selected[kind]===-1?'Off':'')
  const fallback=!streams?'Checking…':external?'Add subtitle file':empty?'Check again':'None'
  return <button className="language-card" onClick={()=>open(kind)} aria-haspopup="dialog"
    disabled={!available} data-track-card={kind} title={names||fallback} aria-label={headings[kind]}>
    <strong>{headings[kind]}
      {available&&<Icon name="right" size={20}/>}
    </strong>
    <span className="language-names">{!streams&&<LoadingRing/>}{!names?fallback:chosen?<span className="chosen">{chosen}</span>:names}</span>
  </button>
}

export function moreAvailable(data?:Details|null) {
  return !!(data&&(data.description||data.cast||data.directors||data.creators||data.writers||data.genres||data.tags||data.countries||data.advisory))
}
function Cast({id,data}:{id:number;data:Details}){
  const people=data.cast.split(/,\s*/).filter(Boolean)
  const portraits=data.portraits||[]
  return <section className="cast-section" aria-label="Cast">
    <h3>Cast</h3>
    <ul className="cast-list">{people.map((name,index)=>{
      const portrait=portraits.find(p=>p.index===index&&p.name===name)
      return <li key={name}>
        <span className="cast-photo" aria-hidden="true">
          {name.split(/\s+/).slice(0,2).map(w=>Array.from(w)[0]).join('')}
          {portrait&&<Face id={id} portrait={portrait}/>}
        </span>
        <span>{name}</span>
      </li>
    })}</ul>
  </section>
}
function Face({id,portrait}:{id:number;portrait:Portrait}){
  const ref=useRef<HTMLImageElement>(null)
  const path='./matched/'+id+'/face-'+portrait.index
  useLayoutEffect(()=>{
    const img=ref.current!
    return bindPoster(img,path,'low',()=>{img.hidden=true})
  },[path])
  return <img ref={ref} draggable={false} alt="" data-file={path} decoding="async" onError={e=>{e.currentTarget.hidden=true}}/>
}

export function MoreDetails({id,data,series}:{id:number;data:Details|null;series:boolean}){
  const fields=[
    ['Genres',data?.genres],['Creators',data?.creators],['Director',data?.directors],
    ['Writers',data?.writers],[series?'This show is':'This movie is',data?.tags],
    ['Countries',data?.countries],['Content advisory',data?.advisory]
  ].filter(([,value])=>value)
  if(!moreAvailable(data))return null
  return <section className="title-extra" aria-label="More Details">
    <div className="full-details" tabIndex={0}>
      <h2>More Details</h2>
      {data?.description&&<p>{data.description}</p>}
      {!!data?.cast&&<Cast id={id} data={data}/>}
      {!!fields.length&&<dl>{fields.map(([key,value])=><div key={key}><dt>{key}</dt><dd>{value}</dd></div>)}</dl>}
    </div>
  </section>
}

export const starring=(people:string)=>people.split(/,\s*/).slice(0,3).join(', ')
export function TitleInfo({item,count,seasons,streams,data}:{item:Video;count:number;seasons:number;streams:Streams|null;data:Details|null}){
  const time=duration(item.duration||streams?.duration||0)
  const pixels=streams?Math.max(streams.width,streams.height):0
  const quality=pixels>=7680?'8K':pixels>=3840?'4K':pixels>=1280?'HD':''
  if(!data) return <div className="summary">{summary({...item,duration:item.duration||streams?.duration||0},count)}</div>
  return <div className="facts">
    <div className="facts-line">
      {!!data.year&&<span className={item.title.endsWith(' '+data.year)?'repeated-year':''}>{data.year}</span>}
      {!!data.maturity&&<span className="rating-label">{data.maturity}</span>}
      {!!seasons?<span>{seasons} {seasons===1?'Season':'Seasons'}</span>:<span>{time||data.runtime}</span>}
      {!!quality&&<span className="resolution">{quality}</span>}
      {!!data.rating&&<span className="imdb">IMDb {data.rating}</span>}
    </div>
    {!!data.advisory&&<div className="advisory">{data.advisory}</div>}
    {!!data.description&&<p className="synopsis">{data.description}</p>}
    {!!data.cast&&<p className="cast starring"><span>Starring</span>
      {!seasons&&!!data.portraits?.length&&<span className="cast-faces" aria-hidden="true">
        {data.portraits.filter(p=>p.index<3).map(p=><span key={p.index} className="cast-photo"><Face id={item.id} portrait={p}/></span>)}
      </span>} {starring(data.cast)}</p>}
    {!!data.creators&&<p className="cast"><span>Creators</span> {data.creators}</p>}
    {!!seasons&&<small className="current-episode">{[code(item),time].filter(Boolean).join('  ·  ')}</small>}
  </div>
}
