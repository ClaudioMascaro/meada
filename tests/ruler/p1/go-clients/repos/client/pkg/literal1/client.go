// Package literal1: the base is a literal written in one constructor.
package literal1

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
	return &Client{BaseURL: "http://literal1.example.test", HTTPClient: &http.Client{}}
}

func (c *Client) GetRepo(ctx context.Context, owner, repo string) error {
	url := fmt.Sprintf("%s/literal1/repos/%s/%s", c.BaseURL, owner, repo)
	req, err := http.NewRequestWithContext(ctx, "GET", url, nil)
	if err != nil {
		return err
	}
	_, err = c.HTTPClient.Do(req)
	return err
}
