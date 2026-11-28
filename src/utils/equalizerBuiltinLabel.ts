import type {EqCatalog,PresetRef} from '../types/equalizer';

export function canonicalBuiltinId(catalog:Pick<EqCatalog,'builtin_aliases'>|null|undefined,id:string):string {
 return catalog?.builtin_aliases?.[id]??id;
}

export function canonicalPresetRef(catalog:Pick<EqCatalog,'builtin_aliases'>|null|undefined,reference:PresetRef):PresetRef {
 return reference.kind==='built_in'?{kind:'built_in',id:canonicalBuiltinId(catalog,reference.id)}:reference;
}

export interface CanonicalPresetGroup {key:string;reference:PresetRef;references:PresetRef[]}

export function groupPresetRefsByCanonical(catalog:Pick<EqCatalog,'builtin_aliases'>|null|undefined,references:PresetRef[]):CanonicalPresetGroup[] {
 const groups=new Map<string,CanonicalPresetGroup>();
 for(const original of references){
  const reference=canonicalPresetRef(catalog,original),key=`${reference.kind}:${reference.id}`;
  const group=groups.get(key)??{key,reference,references:[]};group.references.push(original);groups.set(key,group);
 }
 return [...groups.values()];
}
