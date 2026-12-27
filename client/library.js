"use strict";
// Keep the shelf cheap. Images load when visible. Only Inspect asks for a full inventory.
const shelfCards=[];
const collator=new Intl.Collator(undefined,{sensitivity:"base",numeric:true});
let scanIndex=null, scanning=null, menuIndex, inspectIndex, inspectData, inspectRequest=0;

function readingState(ed) {
  const state=load(ed.id+":position",ed.previous?load(ed.previous+":position",{}):{});
  const percent=state.percent??(state.total?Math.max(1,Math.round((state.index+1)*100/state.total)):0);
  const finished=state.finished??(state.index===state.total-1);
  const status=!state.total?"unread":finished?"finished":"reading";
  const bookmarked=load(ed.id+":bookmarks",ed.previous?load(ed.previous+":bookmarks",[]):[]).length>0;
  const recent=load(ed.id+":lastRead",0);
  return {percent,status,bookmarked,recent};
}
function refreshCard(card) {
  const state=readingState(card.edition);
  const label=card.element.querySelector(".readStatus");
  label.textContent=state.status==="unread"?"Unread":state.status==="finished"?"Finished":state.percent+"%";
  label.style.setProperty("--amount",state.percent+"%");
  label.append(el("i"));
  card.state=state;
}

function binding(ed,i) {
  const cover=el("span","binding");
  cover.style.setProperty("--cloth",["#425848","#873e31","#345068","#583556","#94622e"][i%5]);
  cover.append(el("span","clothTitle",ed.title));
  if (ed.cover) {
    const img=el("img");
    img.alt="";img.loading="lazy";img.decoding="async";
    img.src="/book/"+i+"/"+encodeURIComponent(ed.cover);img.onerror=()=>img.remove();
    cover.append(img);
  }
  return cover;
}
function readVolume(index) {
  closeMenu();
  if ($("inspectDialog").open) $("inspectDialog").close();
  showLibrary(false);
  if (mobile.matches) sidebar(false);
  if (index!==bookIndex) openBook(index).catch(error=>{showLibrary(true);toast(error.message);});
}
function buildLibrary() {
  const list=document.createDocumentFragment();
  const names=new Set();
  books.forEach((ed,i)=>{
    const wrapper=el("div","shelf-item");
    const b=button("",()=>readVolume(i));
    b.className="volume";
    b.title=ed.title;
    const people=ed.credits.filter(c=>c.role==="author").map(c=>c.name);
    people.forEach(person=>names.add(person));
    const author=authors(ed.credits);
    const status=el("span","readStatus");
    b.append(binding(ed,i),el("strong","",ed.title),el("small","",author||ed.lang),status);
    const more=button("",()=>openMenu(i));
    more.className="more";
    more.setAttribute("aria-label","Actions for "+ed.title);
    more.setAttribute("aria-haspopup","menu");
    more.title="Book actions";
    more.append(icon("more"));
    wrapper.append(b,more);
    wrapper.oncontextmenu=e=>{e.preventDefault();openMenu(i,e);};
    wrapper.onkeydown=e=>{
      if (e.key==="ContextMenu" || (e.shiftKey && e.key==="F10")) {
        e.preventDefault();openMenu(i);
      }
    };
    const card={index:i,element:wrapper,edition:ed,author,people,
      search:[ed.title,...ed.credits.map(c=>c.name)].join(" ").toLowerCase()};
    refreshCard(card);
    shelfCards.push(card);
    list.append(wrapper);
  });
  $("titles").replaceChildren(list);
  for (const name of Array.from(names).sort(collator.compare))
    $("filterAuthor").add(new Option(name,name));
  const sort=load("sort","title");
  if (Array.from($("sort").options).some(o=>o.value===sort)) $("sort").value=sort;
}
function arrangeLibrary() {
  const term=$("librarySearch").value.trim().toLowerCase();
  const status=$("filterStatus").value, author=$("filterAuthor").value, scan=$("filterScans").value;
  const count=[status,author,scan].filter(Boolean).length;
  $("filterCount").hidden=!count;
  $("filterCount").textContent=count;
  $("resetFilters").disabled=!count && !term;
  const order=$("sort").value;
  const sorted=[...shelfCards].sort((a,b)=>{
    let delta=0;
    if (order==="recent") delta=b.state.recent-a.state.recent;
    if (order==="progress") delta=b.state.percent-a.state.percent;
    if (order==="author") delta=collator.compare(a.author,b.author);
    return delta || collator.compare(a.edition.title,b.edition.title) || a.index-b.index;
  });
  let visible=0;
  const list=$("titles");
  for (const [rank,card] of sorted.entries()) {
    const hide=!card.search.includes(term) || (author && !card.people.includes(author)) ||
      (status && (status==="bookmarked"?!card.state.bookmarked:card.state.status!==status)) ||
      (scan && scanIndex && scanIndex[card.index] !== (scan==="yes"));
    card.element.hidden=!!hide;
    if (list.children[rank]!==card.element) list.insertBefore(card.element,list.children[rank]);
    if (!hide) visible++;
  }
  $("empty").hidden=visible>0;
  $("total").textContent=visible;
  if (scan && !scanIndex && !scanning) indexScans();
}
function indexScans() {
  $("titles").setAttribute("aria-busy","true");
  scanning=fetch("/scans").then(r=>{
    if (!r.ok) throw Error();
    return r.json();
  }).then(data=>{scanIndex=data;arrangeLibrary();}).catch(()=>{
    $("filterScans").value="";
    toast("Could not read page scan information.");
    arrangeLibrary();
  }).finally(()=>{scanning=null;$("titles").removeAttribute("aria-busy");});
}
function showLibrary(show) {
  $("selection").hidden=true;
  $("toast").hidden=true;
  getSelection().removeAllRanges();
  $("library").hidden=!show;
  $("shelf").inert=show;
  document.querySelector("main").inert=show;
  if (!show) {vp.focus({preventScroll:true});return;}
  $("librarySearch").value="";
  $("library").scrollTop=0;
  if (!shelfCards.length) buildLibrary();
  else if (book) refreshCard(shelfCards[bookIndex]);
  arrangeLibrary();
  $("resume").hidden=!book;
  if (!mobile.matches) $("librarySearch").focus({preventScroll:true});
}
$("book").onclick=document.querySelector("button.home").onclick=()=>showLibrary(true);
$("resume").onclick=()=>showLibrary(false);
$("librarySearch").oninput=arrangeLibrary;
$("sort").onchange=()=>{save("sort",$("sort").value);arrangeLibrary();};
$("showFilters").onclick=()=>{
  const show=$("filters").hidden;
  $("filters").hidden=!show;
  $("showFilters").setAttribute("aria-expanded",String(show));
};
for (const id of ["filterStatus","filterAuthor","filterScans"]) $(id).onchange=arrangeLibrary;
$("resetFilters").onclick=()=>{
  for (const id of ["filterStatus","filterAuthor","filterScans","librarySearch"]) $(id).value="";
  arrangeLibrary();
};

function openMenu(index,event) {
  menuIndex=index;
  const menu=$("volumeMenu");
  menu.hidden=false;
  const rect=shelfCards[index].element.querySelector(".more").getBoundingClientRect();
  const x=event?.clientX || rect.right-menu.offsetWidth;
  const y=event?.clientY || rect.bottom+4;
  menu.style.left=Math.max(8,Math.min(x,innerWidth-menu.offsetWidth-8))+"px";
  menu.style.top=Math.max(8,Math.min(y,innerHeight-menu.offsetHeight-8))+"px";
  $("menuInspect").focus({preventScroll:true});
}
function closeMenu(restore=false) {
  if ($("volumeMenu").hidden) return;
  $("volumeMenu").hidden=true;
  if (restore) shelfCards[menuIndex].element.querySelector(".volume").focus({preventScroll:true});
}
document.addEventListener("pointerdown",e=>{
  if (!e.target.closest("#volumeMenu,.more")) closeMenu();
});
document.addEventListener("focusin",e=>{if (!e.target.closest("#volumeMenu")) closeMenu();});
$("library").addEventListener("scroll",()=>closeMenu(),{passive:true});
addEventListener("resize",()=>closeMenu());
document.addEventListener("keydown",e=>{
  if ($("library").hidden || $("inspectDialog").open) return;
  if (!$("volumeMenu").hidden) {
    if (e.key==="Escape") {e.preventDefault();closeMenu(true);}
    if (e.key==="ArrowDown" || e.key==="ArrowUp") {
      e.preventDefault();
      (document.activeElement===$("menuRead")?$("menuInspect"):$("menuRead")).focus();
    }
    return;
  }
  if (e.key==="Escape" && book && !$("librarySearch").value) showLibrary(false);
});
$("menuRead").onclick=()=>readVolume(menuIndex);
$("menuInspect").onclick=()=>inspectVolume(menuIndex);
$("inspectRead").onclick=()=>readVolume(inspectIndex);

function byteSize(n) {
  const unit=n>=1048576?1048576:1024;
  return Number((n/unit).toFixed(1)).toLocaleString()+(unit===1024?" KB":" MB");
}
function languageName(tag) {
  try {return new Intl.DisplayNames(["en"],{type:"language"}).of(tag);}
  catch {return tag;}
}
function metadataRow(list,key,value) {
  if (value!==undefined && value!==null && value!=="") {
    list.append(el("dt","",key),el("dd","",String(value)));
  }
}
async function inspectVolume(index) {
  closeMenu(true);
  const request=++inspectRequest;
  inspectIndex=index;inspectData=null;
  const ed=books[index];
  const title=el("div","description");
  title.append(el("h3","",ed.title),el("p","",authors(ed.credits)),
    el("span","format","Noumenon "+ed.nou+" · .nou"));
  $("inspectIdentity").replaceChildren(binding(ed,index),title);
  $("bookDetails").replaceChildren(el("p","","Reading edition…"));
  $("copyMetadata").disabled=true;
  $("inspectDialog").showModal();
  $("inspectDialog").scrollTop=0;
  try {
    const response=await fetch("/inspect/"+index);
    if (!response.ok) throw Error();
    const meta=await response.json();
    if (request!==inspectRequest || !$("inspectDialog").open) return;
    const {previous,...edition}=ed;
    inspectData=JSON.stringify({edition,...meta},null,2);
    $("copyMetadata").disabled=false;
    const facts=el("dl","facts");
    const groups=new Map();
    for (const {role,name} of meta.credits) {
      const whole=ed.credits.some(credit=>credit.role===role && credit.name===name);
      if (whole && role==="author") continue;
      const key=whole?role:"section-"+role;
      if (!groups.has(key)) groups.set(key,[]);
      groups.get(key).push(name);
    }
    for (const [role,names] of groups) {
      const label=role[0].toUpperCase()+role.slice(1).replaceAll("-"," ");
      metadataRow(facts,label+(names.length>1?"s":""),names.join(", "));
    }
    metadataRow(facts,"Language",languageName(ed.lang));
    metadataRow(facts,"File",meta.file+" · "+byteSize(meta.bytes));
    metadataRow(facts,"Imported from",meta.source);
    metadataRow(facts,"Work ID",ed.work);
    metadataRow(facts,"Edition ID",ed.id);
    const counts=el("div","counts");
    for (const [label,value] of [["Sections",meta.counts.sections],["Blocks",meta.counts.blocks],
        ["Notes",meta.counts.notes],["Images",meta.counts.assets],["Page scans",meta.counts.source_pages],["Links",meta.links]]) {
      const item=el("span");
      item.append(el("strong","",value.toLocaleString()),label);
      counts.append(item);
    }
    $("bookDetails").replaceChildren(counts,facts);
    if (meta.uncertain>0) {
      $("bookDetails").append(el("p","reviewHint",meta.uncertain.toLocaleString()+" "+
        (meta.uncertain===1?"page has an uncertain transcript.":"pages have uncertain transcripts.")+" Check the scans before quoting."));
    }
  } catch {
    if(request===inspectRequest) $("bookDetails").replaceChildren(el("p","","Could not inspect this edition. Run nou check on the file."));
  }
}
$("copyMetadata").onclick=async()=>{
  if (!inspectData) return;
  try {
    await navigator.clipboard.writeText(inspectData);
    const button=$("copyMetadata");
    button.lastChild.textContent="Copied";
    setTimeout(()=>button.lastChild.textContent="Copy details",1500);
  } catch {window.prompt("Copy book details",inspectData);}
};
