// Package literal2: the base is a literal written in two constructors, and the call builds its URL
// with fmt.Sprintf in a local variable.
package literal2

import (
	"context"
	"fmt"
	"net/http"
	"time"
)

type Client struct {
	BaseURL    string
	HTTPClient *http.Client
	token      string
}

func NewClient(token string) *Client {
	return &Client{
		BaseURL:    "http://literal2.example.test",
		token:      token,
		HTTPClient: &http.Client{Timeout: 30 * time.Second},
	}
}

func NewAppClient(app string) (*Client, error) {
	if app == "" {
		return nil, fmt.Errorf("no app")
	}
	return &Client{
		BaseURL:    "http://literal2.example.test",
		HTTPClient: &http.Client{Timeout: 30 * time.Second},
	}, nil
}

func (c *Client) GetRepo(ctx context.Context, owner, repo string) error {
	url := fmt.Sprintf("%s/literal2/repos/%s/%s", c.BaseURL, owner, repo)
	req, err := http.NewRequestWithContext(ctx, "GET", url, nil)
	if err != nil {
		return err
	}
	_, err = c.HTTPClient.Do(req)
	return err
}
