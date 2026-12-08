// Package literal1d: as literal1, and one function builds the client and calls the method.
package literal1d

import (
	"context"
	"fmt"
	"net/http"
)

type Client struct {
	BaseURL    string
	HTTPClient *http.Client
}

func NewClient() *Client {
	return &Client{BaseURL: "http://literal1d.example.test", HTTPClient: &http.Client{}}
}

func (c *Client) GetRepo(ctx context.Context, owner, repo string) error {
	url := fmt.Sprintf("%s/literal1d/repos/%s/%s", c.BaseURL, owner, repo)
	req, err := http.NewRequestWithContext(ctx, "GET", url, nil)
	if err != nil {
		return err
	}
	_, err = c.HTTPClient.Do(req)
	return err
}

func Run(ctx context.Context) error {
	c := NewClient()
	return c.GetRepo(ctx, "o", "r")
}
