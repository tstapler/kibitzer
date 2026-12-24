package etl

type CSVImport struct {
	Status string
	Done   int
	Total  int
	Delim  rune
}

func (c *CSVImport) Start()            { c.Status = "running" }
func (c *CSVImport) Progress() float64 { return float64(c.Done) / float64(c.Total) }
func (c *CSVImport) Finish()           { c.Status = "done" }
