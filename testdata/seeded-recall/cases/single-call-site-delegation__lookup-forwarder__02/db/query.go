package db

func Name(t *Table, id int) string {
	v, _ := findRow(t, id)
	return v
}

func findRow(t *Table, id int) (string, bool) { return t.Lookup(id) }
