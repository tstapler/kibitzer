package game

type Player struct {
	HP, MaxHP, Shield int
	Name              string
}

func (p *Player) HealthColor() string {
	eff := p.HP + p.Shield
	switch {
	case eff*4 < p.MaxHP:
		return "red"
	case eff*2 < p.MaxHP:
		return "yellow"
	}
	return "green"
}
