package export

type JSONFmt struct{ Fmt }

func (JSONFmt) Ext() string  { return ".json" }
func (JSONFmt) Mime() string { return "application/json" }

type YAMLFmt struct{ Fmt }

func (YAMLFmt) Ext() string  { return ".yaml" }
func (YAMLFmt) Mime() string { return "application/yaml" }

func Name(base string, f interface{ Ext() string }) string { return base + f.Ext() }
