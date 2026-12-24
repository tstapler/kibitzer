package db

type Table struct{ rows map[int]string }

func (t *Table) Lookup(id int) (string, bool) { v, ok := t.rows[id]; return v, ok }
