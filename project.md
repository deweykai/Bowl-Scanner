# Bowl Packing Scanner

Create a web app which will be used to scan labels to track where they are packed. The architecture will use svelte for the front end and rust for the backend, and sqlite for the database.

This app will be used for tracking the location of bowls. After a user logs in, at the top of the main screen they will be able to set a source location which will be used to record where bowls are coming from. From there, they can create or select a new package which will open on a new page. The package screen will list the source of the package, the package destination, a package reference number which will auto populate a sequential id (PKG0003). The id counter is shared for all users. The current date for the package, and a list of bowls which will be in the package. The user can create a new row to add to the list of bowls. When a user adds a bowl, they can add a serial number, a photo of the serial number label, and additional photos. These photos will stored so that package contents can be verified at a later date if necessary. 

To help automate package details, when the photo of the serial number label is uploaded, it will be used to auto populate and verify bowl details. These fields include "size", "note", "previous location", "material", and "alchemy". For the sake of user experience, this will be done asynchronously. After the photo is uploaded, the user can move into the next bowl. While information is being checked they will have a yellow mark. When the information is verified, it will have a green check. If the information fails to verify, it will be show a red exclamation mark. Bowl information can also be manually verified if the check fails. The OCR and backend data retrieval will be implemented at a later stage. 

Package are in 2 states, pending and closed. Package can only be closed once all bowls are verified. 

Bowl entries are done per package. So a bowl could potentially have 2 database entries.

There should be simple user management, where a user can update their password and display name.  When the app is run for the first time with no users, a screen to create the first user will appear. Users will store other settings in the future such as api keys for lookup services.