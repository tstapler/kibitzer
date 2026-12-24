package docs

type Spreadsheet struct{ Document }
type Note struct{ Document }
type Memo struct{ Document }

func (s *Spreadsheet) ToCSV() string {
	out := ""
	for _, l := range s.Lines {
		out += l + ","
	}
	return out
}

func Export(s *Spreadsheet) string { return s.ToCSV() }
func Count(n *Note, m *Memo) int   { return n.Len() + m.Len() }
