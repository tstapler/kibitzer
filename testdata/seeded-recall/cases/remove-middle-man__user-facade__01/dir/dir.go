package dir

import "m/store"

type Directory struct{ s *store.Store }

func New(s *store.Store) *Directory { return &Directory{s: s} }

func (d *Directory) Get(k string) string { return d.s.Get(k) }
func (d *Directory) Put(k, v string)     { d.s.Put(k, v) }
func (d *Directory) Delete(k string)     { d.s.Delete(k) }
func (d *Directory) Len() int            { return d.s.Len() }
