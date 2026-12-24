package registry

var handlers = map[string]func() string{}

func Register(name string, h func() string) { handlers[name] = h }

func Call(name string) string {
	if h, ok := handlers[name]; ok {
		return h()
	}
	return ""
}
