package etl

type XMLImport struct {
	Status string
	Done   int
	Total  int
	Root   string
}

func (x *XMLImport) Start()            { x.Status = "running" }
func (x *XMLImport) Progress() float64 { return float64(x.Done) / float64(x.Total) }
func (x *XMLImport) Finish()           { x.Status = "done" }
