package export

type Fmt struct{}

func (Fmt) Ext() string  { return "" }
func (Fmt) Mime() string { return "text/plain" }
