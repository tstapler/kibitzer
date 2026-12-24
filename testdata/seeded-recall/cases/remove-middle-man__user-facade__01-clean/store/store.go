package store

type Store struct{ m map[string]string }

func New() *Store                    { return &Store{m: map[string]string{}} }
func (s *Store) Get(k string) string { return s.m[k] }
func (s *Store) Put(k, v string)     { s.m[k] = v }
func (s *Store) Delete(k string)     { delete(s.m, k) }
func (s *Store) Len() int            { return len(s.m) }
