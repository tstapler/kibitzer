package metrics

type Registry struct{ counts map[string]int }

func NewRegistry() *Registry { return &Registry{counts: map[string]int{}} }

func (r *Registry) Inc(name string)       { r.counts[name]++ }
func (r *Registry) Count(name string) int { return r.counts[name] }
func (r *Registry) Names() []string {
	var out []string
	for k := range r.counts {
		out = append(out, k)
	}
	return out
}
