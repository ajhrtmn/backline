# Welcome to the ASIO 2.3 SDK Interfaces

<p align="center">
<img src="Steinberg ASIO Logo Artwork/ASIO-compatible-logo-Steinberg-TM-BW.png" alt="ASIO Logo" width="150"/>

</p>

This repository contains the interface definitions and examples for **ASIO 2.3** (Audio Stream Input/Output), Steinberg's low-latency, high-performance audio standard.
 
## Table Of Contents

1. [Introduction](#100)
1. [Dual Licensing](#200)
1. [Trademark and Logo Usage](#300)
1. [Additional Resources](#500)
1. [Contributing](#600)
1. [Frequently Asked Questions (FAQ)](#400)

<div id='100'/>

## Introduction

Audio Stream Input/Output (ASIO) fulfills the requirements of professional audio recording and playback by supporting variable bit depths and sample rates, multi-channel operation, and synchronization. This ensures low latency, high performance, straightforward setup, and stable audio recording for the user.  

The entire system becomes controllable and offers complete and immediate access to the audio system's capabilities. Since its introduction, ASIO has become a supported standard by leading audio hardware manufacturers. 

<div id='200'/>

## Dual Licensing

Developers can choose between two licensing options: 
 - Use of the **proprietary ASIO SDK license**, for use cases that benefit from closed-source licensing.
 - Adopt the [GNU General Public License (GPL) Version 3](https://www.gnu.org/licenses/gpl-3.0.en.html) for full open-source integration.

Both options grant access to the same SDK. 
 
<div id='300'/>

## Trademark and Logo Usage 

### General Principle 

Trademark usage (e.g. "**ASIO**" name or logo) is optional under [GPLv3 License](https://www.gnu.org/licenses/gpl-3.0.en.html), but, if used, must comply with Steinberg's official trademark rules, just like under the proprietary license.

<img src="Steinberg ASIO Logo Artwork/ASIO-compatible-logo-Steinberg-TM-BW.png" alt="ASIO Logo" width="150"/>
 
### Permitted Use (if selected) 

If you choose to use the **ASIO** Compatible Logo or refer to the **ASIO** trademark under either license:

- Logos must be used in unaltered form.
- Use must follow the official usage guidelines provided in the SDK.
- Use the trademark and logo only in connection with ASIO-compatible products. Examples include:
    - Splash screens
    - About boxes
    - Product websites
    - Documentation and manuals

This ensures legal compliance and brand consistency. 

### Prohibited Use 

- Using “ASIO” (or derivatives like “ASIOi”) in company or product names.
- Applying the logo or trademark to non-ASIO-compatible products.
- Associating the trademark with offensive, obscene, or inappropriate content.

---
### ASIO Trademark and/or ASIO Compatible Logo

(Applies If Trademark or Logo Is Used — **GPLv3** or **Proprietary**) 

If you choose to display the **ASIO** trademark and/or **ASIO Compatible Logo**, you must observe the *Steinberg ASIO Usage Guidelines*. 

*Purpose*: To assist Steinberg in enforcing and protecting the **ASIO** trademark in international jurisdictions.


### Notes for Open-Source Developers 

- The *Steinberg ASIO Usage Guidelines* are included in the SDK.
- Use of branding is not required under [GPLv3 License](https://www.gnu.org/licenses/gpl-3.0.en.html), but if you choose to use it, trademark compliance is mandatory.
- Non-compliance with logo guidelines does not affect your **GPLv3** rights (but may result in trademark violations).

### Best Practice Recommendation 

Although optional, we encourage developers using **ASIO** under [GPLv3 License](https://www.gnu.org/licenses/gpl-3.0.en.html) to follow the *Steinberg ASIO Usage Guidelines*: 

It fosters ecosystem-wide recognition, improves end-user trust, and supports the long-term visibility of the **ASIO** brand.

<div id='500'/>

## Additional Resources

- [GPLv3 License Text (GNU.org)](https://www.gnu.org/licenses/gpl-3.0.en.html) 
- [Wikipedia: GNU General Public License Version 3](https://en.wikipedia.org/wiki/GNU_General_Public_License#Version_3)
- [ASIO Forum](https://forums.steinberg.net/c/developer/asio)
- Questions? Contact: [reception@steinberg.de](mailto:reception@steinberg.de)

<div id='600'/>

## Contributing

For bug reports and feature requests, please visit the [ASIO/VST3 Developer Forum](https://sdk.steinberg.net).

<div id='400'/>

## Frequently Asked Questions (FAQ)

**ASIO SDK Proprietary Licensing FAQ**

Common questions for companies and individual developers.

A practical guide to the proprietary ASIO SDK licensing process, product distribution, trademark requirements and technical support.

---

>| **BEFORE CONTACTING STEINBERG**                                       |
>| --- |
>| Please check this FAQ first. If your question is answered here, no additional confirmation from Steinberg is required.     |

---
>| **LICENSING QUESTIONS** | **SIGNED AGREEMENTS** | **TECHNICAL SUPPORT** |
>| --- | --- | --- |
>| **Start with this FAQ** | **Submit by email** | **ASIO Developer Forum** |
>| Individuals, fees, product scope, beta releases, and the contract process. | <sdklicenseagreements@steinberg.de> | [ASIO Developer Forum](https://forums.steinberg.net/c/developer/asio/104) |

---
This FAQ provides general information about the proprietary Steinberg ASIO SDK licensing process. For legally binding terms, please refer to the current Steinberg ASIO SDK Licensing Agreement and the applicable ASIO Usage Guidelines. In the event of any inconsistency, those documents prevail.

---
**IN THIS FAQ**

| Section | Topic | Summary |
| --- | --- | --- |
| **01** | **Getting licensed** | Who needs a license, individual developers, submission, and countersignature |
| **02** | **Distribution & product scope** | Betas, multiple products, and changes of legal entity |
| **03** | **Development & SDK usage** | JUCE/PortAudio, ASIO hosts, and SDK versions |
| **04** | **Trademark & branding** | ASIO name, attribution, logo, and product approval |
| **05** | **Technical support & contacts** | Developer forum, partners, updates, and contact routing |

# 01 GETTING LICENSED

Who needs the proprietary license, how to sign it and where to submit it.

## 01.1. Do I need the proprietary ASIO SDK license?

If you intend to develop and distribute a proprietary or closed-source product using the ASIO SDK, you should use the proprietary Steinberg ASIO SDK license.

This applies to both applications that act as an ASIO host and products implementing an ASIO driver.

If you intend to use the ASIO SDK under its open-source license instead, please review the applicable open-source license terms carefully and ensure that they are compatible with your project.

## 01.2. Is the proprietary ASIO SDK license free of charge?

Yes. The proprietary Steinberg ASIO SDK license is royalty-free.
Steinberg does not charge any of the following standard fees or royalties:

- application fee
- license execution fee
- SDK download fee
- annual or renewal fee
- per-developer fee
- per-product fee
- per-unit fee
- revenue-based royalty

## 01.3. Can an individual developer enter into the proprietary ASIO SDK Licensing Agreement?

Yes. You do not need to have a registered company. Individual developers may enter into the proprietary ASIO SDK Licensing Agreement in their own name.

If you are signing as an individual, please complete the relevant fields as follows:

**Company / Organization / Individual:** Your full legal name

**Represented by:** Your full legal name

**Title:** Individual Developer

Please also provide your complete address and the requested technical contact information.

## 01.4. I use a project or brand name but do not have a registered company. What should I enter?

The agreement must be entered into by the actual legal person or legal entity.

If your product or brand name is not a separate legal entity, please enter your full legal name as the Licensee. You may use your project or brand name commercially, but the Licensing Agreement itself should identify the person or company that is legally responsible for the
product.

## 01.5. Where do I send the signed agreement?

Please send the completed and signed agreement as a PDF to:

> <sdklicenseagreements@steinberg.de>

Please use this address specifically to submit completed ASIO SDK Licensing Agreements.

## 01.6. Are electronic signatures accepted?

Yes. Steinberg accepts electronically signed PDFs as well as scanned copies of manually signed agreements. Please make sure that the signature is visible in the PDF before submitting the document.

## 01.7. What happens after I submit the agreement?

Steinberg will review the submitted agreement and arrange for countersignature. After the signature process has been completed, we will return the fully executed agreement to you for your records.

You do not need to send a separate application or product registration form unless Steinberg specifically requests additional information.

## 01.8. I submitted a signed ASIO SDK Licensing Agreement some time ago but have not yet received the countersigned copy. What should I do?

Due to the number of licensing requests we receive, the countersignature process may take some time.

> If you have already submitted your signed agreement to Steinberg - including submissions previously sent to [**reception@steinberg.de**](mailto:reception@steinberg.de) - **please do not send the agreement again to <sdklicenseagreements@steinberg.de>**. Your original submission remains valid and will continue to be processed.

In almost all cases, properly submitted agreements are processed without any further action being required from the applicant. Therefore, **please do not send a status inquiry or submit the agreement again within the first 30 days after your original submission**. Duplicate submissions and early status inquiries may increase the overall processing workload and can delay the process.

If you have not received the countersigned agreement **more than 30 days after your original submission**, you may contact us at:

>[**sdklicenseagreements@steinberg.de**](mailto:sdklicenseagreements@steinberg.de)

Please include:

- your full name;
- your company or organization name, if applicable;
- the email address used for the original submission; and
- the date on which the agreement was originally sent.

We will then check the status of your submission.

Please take the processing time into account when planning a public beta, commercial release, or other external distribution of an ASIO-enabled product.

# 02 DISTRIBUTION & PRODUCT SCOPE

When the license is needed and how broadly one agreement applies.

## 02.1. May I start development before receiving the countersigned agreement?

Yes. You may develop and test your product internally while the agreement is being processed.

However, the proprietary Licensing Agreement becomes effective once it has been signed by both parties. You should therefore complete the licensing process before distributing an ASIO-enabled build externally.

## 02.2. Does the license also apply to a free beta, demo or trial version?

Yes. The proprietary licensing requirements do not depend on whether your product is sold commercially or distributed free of charge.

A free beta, demo, or trial distributed to the public is still a distributed product. If you plan to distribute an ASIO-enabled proprietary product externally, please complete the licensing process beforehand.

## 02.3. Do I need a new ASIO license for every product?

No. The proprietary ASIO SDK license is entered into with the Licensee, not with an individual product.

Once your company or you as an individual have entered into the agreement, you may use ASIO in multiple products covered by that agreement, provided that all products comply with the applicable licensing terms and ASIO Usage Guidelines.

You do not need to inform Steinberg or enter into a new agreement each time you release another ASIO-enabled product.

## 02.4. What if my company or legal entity changes later?

The license is granted to the legal person or legal entity identified in the agreement.

If you initially sign as an individual and later transfer the product to a newly incorporated company, or if the contracting legal entity otherwise changes, please contact Steinberg before the transfer. A license should not be assumed to transfer automatically from one legal
entity to another.

# 03 DEVELOPMENT & SDK USAGE

Frameworks, host applications and SDK versions.

## 03.1. Can I use ASIO through JUCE, PortAudio, or another framework?

Yes, the use of a third-party framework or abstraction layer is not in itself prohibited by the proprietary ASIO SDK Licensing Agreement.

The important requirement is that the ASIO SDK itself must not be redistributed as a standalone SDK or otherwise made available as a reusable development toolkit for third parties.

You are responsible for ensuring that your use of third-party frameworks and their respective licenses is compatible with your product and licensing model. Steinberg cannot provide legal advice regarding third-party license compatibility.

## 03.2. I only want to access existing ASIO drivers. Do I still need a license?

If your proprietary application uses the ASIO SDK or ASIO interface technology to communicate with ASIO drivers, the proprietary ASIO licensing terms apply even if you are not developing an ASIO driver yourself.

This is common for DAWs, recording applications, live audio applications and other ASIO host applications.

## 03.3. Which version of the ASIO SDK should I use?

Please use the current ASIO SDK package provided by Steinberg for new development and releases.

>**Latest ASIO SDK:** <https://www.steinberg.net/asiosdk>

## 03.4. Does the license have to be renewed for every new ASIO SDK version?

Normally, no. The proprietary license is not intended to require a new agreement for every minor SDK update.

Please refer to the current agreement for the provisions governing new or substantially revised SDK versions and licensing terms.

# 04 TRADEMARK & BRANDING

How to use the ASIO name, trademark attribution and the ASIO Compatible Logo.

## 04.1. What are the requirements for using the ASIO name and ASIO Compatible Logo?

Products using ASIO must comply with the trademark, attribution and logo requirements set out in the Licensing Agreement and the current ASIO Usage Guidelines.

In particular, the ASIO trademark and ASIO Compatible Logo must be used in accordance with those guidelines on applicable product websites, documentation, application UI, and other relevant product materials.

The required trademark attribution is:

> **"ASIO is a registered trademark of Steinberg Media Technologies GmbH"**

Please consult the current ASIO Usage Guidelines for the detailed requirements concerning placement, presentation and use of the ASIO Compatible Logo.

## 04.2. Where can I obtain the ASIO Compatible Logo?

The ASIO Compatible Logo artwork and the corresponding usage information are provided as part of the ASIO SDK materials. Please use only the official artwork and follow the current ASIO Usage Guidelines.

## 04.3. Does Steinberg need to approve or certify my product before release?

There is no standard mandatory paid ASIO product certification or approval process. You are responsible for ensuring that your product complies with the ASIO SDK Licensing Agreement and the applicable ASIO Usage Guidelines.

# 05 TECHNICAL SUPPORT & CONTACTS

Where to ask technical questions and when to contact Steinberg directly.

## 05.1. Where can I ask technical questions about ASIO?

For technical questions concerning the ASIO SDK, driver or host implementation, buffer handling, latency, multi-client behavior, routing, clocking or similar development topics, please use the Steinberg ASIO Developer Forum:

> **ASIO Developer Forum:** <https://forums.steinberg.net/c/developer/asio/104>

The forum is the preferred place for technical ASIO development questions. Please include relevant technical information, such as the ASIO SDK version, operating system, audio hardware and driver version, application architecture, and reproducible steps where applicable.

## 05.2. Can Steinberg recommend a developer or development partner?

Steinberg does not provide a standard developer assignment or matchmaking service for ASIO implementation projects. The ASIO Developer Forum may nevertheless be useful for exchanging information with developers experienced in ASIO development.

## 05.3. Do I need to contact Steinberg before releasing an update or a new version of my product?

Normally, no. As long as the same Licensee remains responsible for the product and the product continues to comply with the Licensing Agreement and ASIO Usage Guidelines, you do not need to notify Steinberg about every product update, new version or additional ASIO-enabled product.

## 05.4. Where should I send technical questions?

Please do not send technical ASIO development questions to the license agreement submission address.

> **Technical questions:** <https://forums.steinberg.net/c/developer/asio/104>

The address below should primarily be used for submitting completed licensing agreements and licensing questions that cannot be answered by this FAQ or the Licensing Agreement itself:

> <sdklicenseagreements@steinberg.de>

---

| **QUICK ROUTING** |  |
| --- | --- |
| **Common licensing question?** | Check this FAQ first.       |
| **Signed agreement?** | <sdklicenseagreements@steinberg.de> |
| **Technical ASIO question?** | Use the ASIO Developer Forum. |

