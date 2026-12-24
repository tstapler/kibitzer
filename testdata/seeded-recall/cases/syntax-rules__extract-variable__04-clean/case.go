package ranking

type Doc struct {
	Clicks, Views, AgeDays int
	Rating                 float64
}

// Score ranks a document for search results.
func Score(d Doc) float64 {
	clickRate := float64(d.Clicks) / float64(d.Views+1)
	ratingShare := d.Rating / 5
	freshness := 1 / (1 + float64(d.AgeDays)/30)
	lowTrafficPenalty := 0.0
	if d.Views < 10 {
		lowTrafficPenalty = 0.1
	}
	return clickRate*0.5 + ratingShare*0.3 + freshness*0.2 - lowTrafficPenalty
}
