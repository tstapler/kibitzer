package db

func Name(t *Table, id int) string {
	v, _ := t.Lookup(id)
	return v
}
