package settings

import "maps"

type Profile struct {
	name   string
	labels map[string]string
}

func NewProfile(name string) *Profile {
	return &Profile{name: name, labels: map[string]string{}}
}

func (p *Profile) SetLabel(k, v string) { p.labels[k] = v }

func (p *Profile) Labels() map[string]string {
	return maps.Clone(p.labels)
}

func (p *Profile) Name() string { return p.name }
