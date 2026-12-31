import {LoadingRing} from './loading'
import {useEffect,useLayoutEffect,useMemo,useRef,useState} from 'react'
import {Icon} from './icons'
import {code,duration,preference,send,useHost,type Playlist,type Video} from './native'
import './playlists.css'

type Section='main'|'lists'|'add'|'new'|'copy'|'rename'|'clear'|'delete'
let serial=0
const limit=256
const label=(v:Video)=>v.title+(v.episode==null?'':' · '+code(v))

// The player always sees the actual saved order, including after a shuffle.
// Keep the part that has already played in place.
function shuffle(ids:number[],begin:number) {
  const result=ids.slice()
  for(let i=result.length-1;i>begin;i--){
    const j=begin+Math.floor(Math.random()*(i-begin+1))
    ;[result[i],result[j]]=[result[j],result[i]]
  }
  if(result.length-begin>1&&result.every((v,i)=>v===ids[i]))result.push(result.splice(begin,1)[0])
  return result
}

export function Playlists({item,playing=false,active,close}:{item?:Video;playing?:boolean;active?:number;close:()=>void}){
  const lists=useHost('playlists')||[]
  const result=useHost('listResult')
  const {items,rows}=useHost('library')
  const lookup=useMemo(()=>new Map(items.map(v=>[v.id,v])),[items])
  const [selected,pick]=useState(active??0)
  const [view,show]=useState<Section>('main')
  const [title,setTitle]=useState('')
  const [query,search]=useState('')
  const [page,more]=useState(36)
  const [pending,waitFor]=useState(0)
  const [error,fail]=useState('')
  const returnTo=useRef<Section>('main')
  const box=useRef<HTMLDivElement>(null)
  const list=lists.find(l=>l.id===selected)||lists[0]
  const ids=list?.ids||[]
  const current=playing&&active===list?.id&&item?ids.indexOf(item.id):-1
  const partOf=item?ids.includes(item.id):false
  const visible=ids.map(id=>lookup.get(id)).filter((v):v is Video=>!!v)
  const go=(next:Section)=>{
    show(next);fail('');setTitle(next==='rename'?list.title:'');search('');more(36)
  }
  useLayoutEffect(()=>{
    const back=(e:KeyboardEvent)=>{
      if(view==='main'||(e.key!=='Escape'&&e.key!=='BrowserBack'))return
      e.preventDefault()
      show('main');fail('')
    }
    window.addEventListener('keydown',back,true)
    if(box.current?.parentElement)box.current.parentElement.scrollTop=0
    if(document.body.dataset.remote==='true')box.current?.querySelector<HTMLElement>('[data-initial],input')?.focus({preventScroll:true})
    return ()=>window.removeEventListener('keydown',back,true)
  },[view,selected])
  useEffect(()=>{
    if(!pending)return
    if(result?.request===pending){
      waitFor(0)
      if(result.error||result.selected==null){fail('Could not save. Check the name and try again.');return}
      pick(result.selected);show(returnTo.current)
      return
    }
    const timeout=window.setTimeout(()=>{waitFor(0);fail('No reply. Reopen the list to check your changes.')},5000)
    return ()=>window.clearTimeout(timeout)
  },[pending,result])
  if(!list)return <p>Playlists are unavailable.</p>
  const save=(change:Record<string,unknown>,after:Section='main')=>{
    if(pending)return
    const value=++serial
    fail('');returnTo.current=after;waitFor(value)
    send('editPlaylist',{change,value})
  }
  const update=(changes:Partial<Playlist>,after:Section='main')=>save({op:'save',...list,...changes},after)
  const play=(id:number)=>{
    if(!lookup.has(id)||pending)return
    send('playList',{id,list:list.id,origin:playing?item?.id:0});close()
  }
  const add=(values:number[],after:Section='main')=>{
    const next=Array.from(new Set([...ids,...values]))
    if(next.length>limit){fail('A playlist holds up to '+limit+' items.');return}
    update({ids:next},after)
  }
  const move=(i:number,by:number)=>{
    const next=ids.slice()
    next.splice(i+by,0,next.splice(i,1)[0]);update({ids:next})
  }
  const series=item?.episode!=null?rows.find(r=>r.entries.some(i=>items[i]?.id===item.id))?.entries.map(i=>items[i].id):undefined
  const choices=view==='add'?items.filter(v=>!ids.includes(v.id)&&label(v).toLocaleLowerCase().includes(query.trim().toLocaleLowerCase())):[]
  const duplicate=lists.some(v=>(view!=='rename'||list.id!==v.id)&&v.title.toLocaleLowerCase()===title.trim().toLocaleLowerCase())
  const canSave=!!title.trim()&&!duplicate&&!pending
  function nameList(){
    if(!canSave)return
    if(view==='rename')update({title:title.trim()})
    else save({op:'save',title:title.trim(),ids:view==='copy'?ids:[],looping:view==='copy'&&list.looping})
  }
  const naming=view==='new'||view==='rename'||view==='copy'
  return <div className="playlists" aria-busy={!!pending} ref={box}>
    {view!=='main'&&<button className="q-back" onClick={()=>go('main')}>{pending&&!naming&&view!=='delete'&&view!=='clear'?<LoadingRing/>:<Icon name="back" size={17}/>}{list.title}</button>}
    {error&&<p role="alert">{error}</p>}
    {view==='lists'&&<>
      {lists.map(l=><button key={l.id} className="choice" data-initial={l.id===list.id?'':undefined} aria-pressed={l.id===list.id}
        onClick={()=>{pick(l.id);go('main')}}>{l.title}<span>{l.ids.length}</span></button>)}
      <button className="choice" disabled={lists.length>48} onClick={()=>go('new')}>New playlist<Icon name="add" size={18}/></button>
    </>}
    {naming&&<form onSubmit={e=>{e.preventDefault();nameList()}}>
      <label>{view==='new'?'New playlist':view==='rename'?'Rename playlist':'Save a copy'}
        <input className="query" aria-label="Playlist name" value={title} placeholder="Playlist name" maxLength={60}
          autoComplete="off" spellCheck={false} onChange={e=>setTitle(e.target.value)}/>
      </label>
      {duplicate&&<p>Choose a different name.</p>}
      <button className="choice" type="submit" disabled={!canSave}>Save{!!pending&&<LoadingRing/>}</button>
    </form>}
    {view==='add'&&<>
      <input type="search" className="query" aria-label="Search your library" placeholder="Search your library" autoComplete="off"
        value={query} onChange={e=>{search(e.target.value);more(36)}}/>
      {!choices.length&&<p>{query.trim()?'No matches.':'Everything in your library is in this list.'}</p>}
      {choices.slice(0,page).map(v=><button className="choice" key={v.id} disabled={!!pending||ids.length>=limit}
        aria-label={'Add '+label(v)} onClick={()=>add([v.id],'add')}>{label(v)}<Icon name="add" size={18}/></button>)}
      {choices.length>page&&<button className="choice" onClick={()=>more(page+36)}>Show more</button>}
    </>}
    {(view==='clear'||view==='delete')&&<>
      <p>{view==='delete'?'Delete this playlist?':'Clear this list?'} Your files will stay in the library.</p>
      <div className="q-commands"><button data-initial onClick={()=>go('main')}>Cancel</button>
      <button disabled={!!pending} onClick={()=>view==='delete'?save({op:'delete',id:list.id}):update({ids:[]})}>
        {!!pending&&<LoadingRing/>}{view==='delete'?'Delete':'Clear'}</button></div>
    </>}
    {view==='main'&&<>
      <div className="q-heading">
        <button data-initial aria-label="Choose playlist" onClick={()=>go('lists')}><strong>{list.title}</strong><Icon name="down" size={18}/></button>
        <small>{!!pending&&<LoadingRing label="Saving playlist"/>} {ids.length} {ids.length===1?'item':'items'}</small>
      </div>
      {item&&!partOf&&<button disabled={!!pending} className="choice" onClick={()=>add([item.id])}>
        Add {label(item)}<Icon name="add" size={18}/></button>}
      {series&&series.length>1&&series.some(id=>!ids.includes(id))&&
        <button className="choice" disabled={!!pending} onClick={()=>add(series)}>Add all episodes<Icon name="add" size={18}/></button>}
      {visible.length>0&&<>
        <div className="q-commands">
          {current>=0?<button disabled={!!pending} onClick={()=>{send('stopList',{id:item!.id});close()}}>Leave list</button>:
            <button disabled={!!pending} className="q-play" onClick={()=>play(playing&&partOf?item!.id:ids[0])}><Icon name="play" size={16}/>{playing&&partOf?'Play from here':'Play all'}</button>}
          <button aria-label="Shuffle remaining" disabled={!!pending||ids.length-current<3}
              onClick={()=>update({ids:shuffle(ids,current+1)})}><Icon name="shuffle" size={20}/></button>
          <button aria-pressed={list.looping} aria-label="Repeat playlist" disabled={!!pending}
              onClick={()=>update({looping:!list.looping})}><Icon name="repeat" size={20}/></button>
          <button aria-label="Add from library" onClick={()=>go('add')}><Icon name="add" size={20}/></button>
        </div>
        {preference('autonext')==='Off'&&<p>Automatic advance is off in Settings.</p>}
        {preference('repeat')==='Current video'&&<p>Repeat current video is on in Settings.</p>}
        <div className="q-rows">{visible.map(v=>{
          const i=ids.indexOf(v.id),name=label(v)
          return <div key={v.id} className={'q-row'+(i===current?' current':'')}>
            <button className="q-title" aria-label={'Play '+name} disabled={!!pending} onClick={()=>play(v.id)}>
              <Icon name={i===current?'audio':'play'} size={15}/>
              <span>{name}<small>{i===current?'Now playing':duration(v.duration)}</small></span>
            </button>
            <button aria-label={'Move '+name+' up'} disabled={!!pending||i===0} onClick={()=>move(i,-1)}><Icon name="down" size={18}/></button>
            <button aria-label={'Move '+name+' down'} disabled={!!pending||i===ids.length-1} onClick={()=>move(i,1)}><Icon name="down" size={18}/></button>
            <button aria-label={'Remove '+name+' from playlist'} disabled={!!pending} onClick={()=>update({ids:ids.filter(id=>id!==v.id)})}><Icon name="close" size={17}/></button>
          </div>
        })}</div>
      </>}
      {!visible.length&&<button className="choice" onClick={()=>go('add')}>Add from library<Icon name="add" size={18}/></button>}
      <div className="q-footer">
        {lists.length<=48&&<button onClick={()=>go(ids.length?'copy':'new')}>{ids.length?'Save a copy':'New playlist'}</button>}
        {list.id>0&&<button onClick={()=>go('rename')}>Rename</button>}
        {ids.length>0&&<button onClick={()=>go('clear')}>Clear list</button>}
        {list.id>0&&<button onClick={()=>go('delete')}>Delete list</button>}
      </div>
    </>}
  </div>
}
