package export

type Fmt struct{ ext, mime string }

var (
	JSON = Fmt{".json", "application/json"}
	YAML = Fmt{".yaml", "application/yaml"}
)

func Name(base string, f Fmt) string { return base + f.ext }
func (f Fmt) Mime() string           { return f.mime }
