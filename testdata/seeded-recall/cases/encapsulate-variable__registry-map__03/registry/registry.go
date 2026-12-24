package registry

var Handlers = map[string]func() string{}

func Call(name string) string {
	if h, ok := Handlers[name]; ok {
		return h()
	}
	return ""
}
