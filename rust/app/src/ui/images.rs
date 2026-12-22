//! Covers and portraits, which Spotify offers in several sizes.

use leptos::prelude::*;
use shared::catalog::Image;

const NO_IMAGE: &str = "/no_data_faded.png";

/// The smallest image that is sharp at `size` pixels.
pub fn best_image(images: &[Image], size: i32) -> String {
    let wanted = f64::from(size) * pixel_ratio();
    let side = |side: Option<i32>| f64::from(side.unwrap_or_default());
    let mut sorted: Vec<_> = images.iter().collect();
    sorted.sort_by_key(|image| {
        i64::from(image.width.unwrap_or_default()) + i64::from(image.height.unwrap_or_default())
    });
    sorted
        .iter()
        .find(|image| side(image.width) > wanted && side(image.height) > wanted)
        .or(sorted.last())
        .map_or_else(|| NO_IMAGE.to_owned(), |image| image.url.clone())
}

pub fn first_image(images: &[Image]) -> String {
    images
        .first()
        .map_or_else(|| NO_IMAGE.to_owned(), |image| image.url.clone())
}

fn pixel_ratio() -> f64 {
    if cfg!(feature = "hydrate") {
        window().device_pixel_ratio()
    } else {
        1.0
    }
}

/// A square image.
#[component]
pub fn IdealImage(
    images: Vec<Image>,
    size: i32,
    #[prop(optional)] class: &'static str,
    #[prop(optional, into)] alt: String,
) -> impl IntoView {
    view! {
        <img
            class=format!("ideal-image-image {class}")
            src=best_image(&images, size)
            alt=alt
            width=size
            height=size
        />
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_smallest_sharp_image() {
        let image = |side: Option<i32>| Image {
            url: format!("{side:?}"),
            height: side,
            width: side,
        };
        let images = [image(Some(640)), image(Some(64)), image(Some(300))];
        assert_eq!(best_image(&images, 48), "Some(64)");
        assert_eq!(best_image(&images, 64), "Some(300)");
        assert_eq!(best_image(&images, 1000), "Some(640)");
        assert_eq!(best_image(&[image(None)], 48), "None");
        assert_eq!(best_image(&[], 48), NO_IMAGE);
        assert_eq!(first_image(&images), "Some(640)");
    }
}
