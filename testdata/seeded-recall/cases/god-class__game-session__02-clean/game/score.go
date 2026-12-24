package game

type Score struct {
	score, combo, lives, highScore int
	multiplier                     float64
}

func (s *Score) Hit(n int)       { s.combo++; s.score += n * s.combo * int(s.multiplier) }
func (s *Score) Miss()           { s.combo = 0; s.lives-- }
func (s *Score) Dead() bool      { return s.lives <= 0 }
func (s *Score) Boost(m float64) { s.multiplier = m }
func (s *Score) Finish() {
	if s.score > s.highScore {
		s.highScore = s.score
	}
}
